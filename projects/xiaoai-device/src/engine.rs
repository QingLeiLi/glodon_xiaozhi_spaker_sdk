use crate::{
    backend::{catalogue, Backend},
    protocol::*,
};
use futures_util::{
    future::BoxFuture,
    stream::{FuturesUnordered, StreamExt},
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, watch, Semaphore};

pub const MAX_BATCH: usize = 32;
pub const MAX_PARALLEL: usize = 4;
pub const MAX_OPERATIONS: usize = 128;
const MAX_BATCH_TIME: Duration = Duration::from_secs(120);

#[derive(Clone)]
struct Prepared {
    command: Command,
    operation: Operation,
}
enum Plan {
    Single(Prepared),
    Batch(Batch, Vec<Prepared>),
}
struct Stored {
    updated: Instant,
    reply: Reply,
    finished: bool,
}

pub struct Engine {
    backend: Arc<dyn Backend>,
    operations: Mutex<HashMap<String, Stored>>,
    events: broadcast::Sender<Value>,
    commands: Semaphore,
    plans: Arc<Semaphore>,
    shutdown: watch::Sender<bool>,
}
impl Engine {
    pub fn new(backend: Arc<dyn Backend>) -> Arc<Self> {
        let (events, _) = broadcast::channel(128);
        let (shutdown, _) = watch::channel(false);
        Arc::new(Self {
            backend,
            operations: Mutex::new(HashMap::new()),
            events,
            commands: Semaphore::new(MAX_PARALLEL),
            plans: Arc::new(Semaphore::new(16)),
            shutdown,
        })
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }
    pub fn shutdown(&self) {
        self.shutdown.send_replace(true);
    }
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
    pub fn publish_event(&self, event: Value) {
        self.events.send(event).ok();
    }
    fn prepare(&self, request: ControlRequest) -> Result<Plan, ApiError> {
        let prepare = |command: Command| -> Result<Prepared, ApiError> {
            let operation = command.validate()?;
            self.backend.available(&operation)?;
            Ok(Prepared { command, operation })
        };
        match request {
            ControlRequest::Single(c) => Ok(Plan::Single(prepare(c)?)),
            ControlRequest::Batch(b) => {
                if b.id.is_empty()
                    || b.id.len() > 128
                    || b.commands.is_empty()
                    || b.commands.len() > MAX_BATCH
                {
                    return Err(ApiError::invalid(
                        "batch id must contain 1..128 bytes; commands must contain 1..32 items",
                    ));
                }
                let mut seen = HashSet::new();
                let mut commands = Vec::new();
                for c in &b.commands {
                    if !seen.insert(c.id.clone()) {
                        return Err(ApiError::invalid("duplicate command id in batch"));
                    }
                    commands.push(prepare(c.clone()).map_err(|e| {
                        ApiError::new(&e.code, format!("command {}: {}", c.id, e.message))
                    })?);
                }
                Ok(Plan::Batch(b, commands))
            }
        }
    }
    pub async fn submit(self: &Arc<Self>, request: ControlRequest) -> Reply {
        let id = request.id().to_owned();
        if *self.shutdown.borrow() {
            return Reply::failed(id, ApiError::new("SHUTTING_DOWN", "service stopping"));
        }
        let plan = match self.prepare(request) {
            Ok(p) => p,
            Err(e) => return Reply::failed(id, e),
        };
        // operation.get 不占执行槽，避免负载期间无法查询运行中的任务。
        if let Plan::Single(Prepared {
            operation: Operation::OperationGet(op),
            ..
        }) = &plan
        {
            return match self.lookup(op) {
                Ok(data) => Reply::ok(id, data),
                Err(e) => Reply::failed(id, e),
            };
        }
        if let Plan::Single(p) = &plan {
            if matches!(
                p.operation,
                Operation::Stop
                    | Operation::PcmStop
                    | Operation::PcmStopStream(_)
                    | Operation::Bluetooth(crate::bluetooth::management::Request::Confirm(_))
            ) {
                return self.dispatch(p.clone()).await;
            }
        }
        if let Plan::Batch(batch, commands) = &plan {
            if batch.wait == Wait::Accepted
                && commands.iter().any(|command| {
                    matches!(
                        command.operation,
                        Operation::Bluetooth(crate::bluetooth::management::Request::List)
                    )
                })
            {
                return Reply::failed(
                    id,
                    ApiError::new("UNSUPPORTED_WAIT", "Bluetooth list requires completed wait"),
                );
            }
        }
        let permit = match self.plans.clone().try_acquire_owned() {
            Ok(p) => p,
            Err(_) => {
                return Reply::failed(
                    id,
                    ApiError::new("CAPACITY_EXCEEDED", "too many active requests"),
                )
            }
        };
        match plan {
            Plan::Single(p) => self.dispatch(p).await,
            Plan::Batch(b, prepared) => {
                if b.wait == Wait::Accepted {
                    let engine = self.clone();
                    let job_id = b.id.clone();
                    self.schedule(
                        id,
                        Box::pin(async move {
                            let _permit = permit;
                            engine.run_batch_timed(b, prepared).await
                        }),
                        job_id,
                    )
                } else {
                    let _permit = permit;
                    self.run_batch_timed(b, prepared).await
                }
            }
        }
    }
    fn lookup(&self, id: &str) -> Result<Value, ApiError> {
        let mut store = self.operations.lock().unwrap();
        store.retain(|_, s| s.updated.elapsed() < Duration::from_secs(600) || !s.finished);
        store
            .get(id)
            .map(|s| serde_json::to_value(&s.reply).unwrap())
            .ok_or_else(|| ApiError::new("NOT_FOUND", "operation not found or expired"))
    }
    fn schedule(
        self: &Arc<Self>,
        id: String,
        future: BoxFuture<'static, Reply>,
        event_id: String,
    ) -> Reply {
        let op_id = new_id();
        {
            let mut store = self.operations.lock().unwrap();
            if store.len() >= MAX_OPERATIONS {
                let oldest = store
                    .iter()
                    .filter(|(_, s)| s.finished)
                    .min_by_key(|(_, s)| s.updated)
                    .map(|(k, _)| k.clone());
                if let Some(key) = oldest {
                    store.remove(&key);
                } else {
                    return Reply::failed(
                        id,
                        ApiError::new("CAPACITY_EXCEEDED", "operation registry full"),
                    );
                }
            }
            let mut running = Reply::ok(id.clone(), json!({"operation_id":op_id}));
            running.status = Status::Running;
            store.insert(
                op_id.clone(),
                Stored {
                    updated: Instant::now(),
                    reply: running,
                    finished: false,
                },
            );
        }
        let engine = self.clone();
        let key = op_id.clone();
        tokio::spawn(async move {
            let result = future.await;
            engine.operations.lock().unwrap().insert(
                key.clone(),
                Stored {
                    updated: Instant::now(),
                    reply: result.clone(),
                    finished: true,
                },
            );
            engine.events.send(json!({"type":"operation.finished","operation_id":key,"request_id":event_id,"result":result})).ok();
        });
        Reply::accepted(id, &op_id)
    }
    async fn dispatch(self: &Arc<Self>, p: Prepared) -> Reply {
        if p.command.wait == Wait::Accepted {
            let engine = self.clone();
            let id = p.command.id.clone();
            let event_id = id.clone();
            self.schedule(
                id,
                Box::pin(async move { engine.run_leaf(p).await }),
                event_id,
            )
        } else {
            self.run_leaf(p).await
        }
    }
    async fn run_leaf(self: &Arc<Self>, p: Prepared) -> Reply {
        let id = p.command.id;
        let timeout = Duration::from_millis(p.command.timeout_ms);
        let mut shutdown = self.shutdown.subscribe();
        if *shutdown.borrow() {
            return Reply::failed(id, ApiError::new("SHUTTING_DOWN", "service stopping"));
        }
        let operation = async {
            // stop 绕过普通命令槽，保证满负载时仍可打断声音。
            let _permit = if matches!(
                p.operation,
                Operation::Stop
                    | Operation::PcmStop
                    | Operation::PcmStopStream(_)
                    | Operation::OperationGet(_)
                    | Operation::Bluetooth(crate::bluetooth::management::Request::Confirm(_))
            ) {
                None
            } else {
                Some(
                    self.commands
                        .acquire()
                        .await
                        .map_err(|_| ApiError::new("SHUTTING_DOWN", "dispatcher closed"))?,
                )
            };
            match &p.operation {
                Operation::Capabilities => Ok(catalogue(self.backend.as_ref())),
                Operation::OperationGet(key) => self.lookup(key),
                op => self.backend.execute(op).await,
            }
        };
        let outcome = tokio::select! {
            _=shutdown.changed()=>Err(ApiError::new("SHUTTING_DOWN","service stopping")),
            r=tokio::time::timeout(timeout,operation)=>match r {Ok(r)=>r,Err(_)=>Err(ApiError::new("TIMEOUT","command exceeded timeout_ms; running command cancelled"))},
        };
        let reply = match outcome {
            Ok(data) => Reply::ok(id, data),
            Err(e) => Reply::failed(id, e),
        };
        if !matches!(
            p.operation,
            Operation::Bluetooth(crate::bluetooth::management::Request::List)
        ) {
            self.events
                .send(json!({"type":"command.finished","result":reply}))
                .ok();
        }
        reply
    }
    async fn run_batch_timed(self: &Arc<Self>, batch: Batch, commands: Vec<Prepared>) -> Reply {
        let id = batch.id.clone();
        match tokio::time::timeout(MAX_BATCH_TIME,self.run_batch(batch,commands)).await {
            Ok(reply)=>reply,
            Err(_)=>Reply::failed(id,ApiError::new("TIMEOUT","batch exceeded 120s; in-flight awaited commands cancelled; accepted operations remain independent")),
        }
    }
    async fn run_batch(self: &Arc<Self>, batch: Batch, commands: Vec<Prepared>) -> Reply {
        let count = commands.len();
        let mut results: Vec<Option<Reply>> = vec![None; count];
        let mut stopped = false;
        if batch.execution == Execution::Sequential {
            for (index, p) in commands.into_iter().enumerate() {
                if stopped {
                    results[index] = Some(skipped(p.command.id));
                    continue;
                }
                let reply = self.dispatch(p).await;
                stopped = reply.status == Status::Failed && batch.on_error == OnError::Stop;
                results[index] = Some(reply);
            }
        } else {
            let mut remaining = commands.into_iter().enumerate();
            let mut active = FuturesUnordered::new();
            for _ in 0..MAX_PARALLEL {
                if let Some((index, p)) = remaining.next() {
                    active.push(self.parallel_item(index, p));
                }
            }
            while let Some((index, reply)) = active.next().await {
                stopped |= reply.status == Status::Failed && batch.on_error == OnError::Stop;
                results[index] = Some(reply);
                if !stopped {
                    if let Some((index, p)) = remaining.next() {
                        active.push(self.parallel_item(index, p));
                    }
                }
            }
            for (index, p) in remaining {
                results[index] = Some(skipped(p.command.id));
            }
        }
        let results: Vec<Reply> = results.into_iter().map(Option::unwrap).collect();
        let failed = results.iter().any(|r| r.status == Status::Failed);
        let any_success = results
            .iter()
            .any(|r| matches!(r.status, Status::Completed | Status::Accepted));
        let status = if failed {
            if any_success {
                Status::PartialFailed
            } else {
                Status::Failed
            }
        } else if results.iter().any(|r| r.status == Status::Accepted) {
            Status::Accepted
        } else {
            Status::Completed
        };
        Reply {
            id: batch.id,
            status,
            data: Some(
                json!({"count":count,"execution":batch.execution,"on_error":batch.on_error}),
            ),
            error: None,
            results: Some(results),
        }
    }
    fn parallel_item(self: &Arc<Self>, index: usize, p: Prepared) -> BoxFuture<'_, (usize, Reply)> {
        Box::pin(async move { (index, self.dispatch(p).await) })
    }
}
fn skipped(id: String) -> Reply {
    Reply {
        id,
        status: Status::Skipped,
        data: Some(json!({"reason":"STOPPED_ON_ERROR"})),
        error: None,
        results: None,
    }
}
