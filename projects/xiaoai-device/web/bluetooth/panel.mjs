const element = id => document.getElementById(id);
const dialog = element('dialog');
const labels = {
  scan: ['正在扫描附近设备…', '扫描完成。'],
  pair: ['正在配对，请留意音响上的提示。', '已完成配对和连接。'],
  connect: ['正在连接…', '已发送连接请求。'],
  disconnect: ['正在断开…', '已断开。'],
  forget: ['正在删除配对记录…', '已忘记设备。'],
};
const errors = {
  UNAUTHORIZED: '令牌不正确，请重新输入。',
  CAPABILITY_UNAVAILABLE: '蓝牙管理暂不可用。请确认设备使用支持 BlueZ 的固件，且蓝牙适配器已启动。',
  BLUETOOTH_DEVICE_NOT_FOUND: '设备当前不可用。将音响切到配对模式后重新扫描。',
  BLUETOOTH_PAIRING_FAILED: '配对失败。确认音响仍处于配对模式，然后重试。',
  BLUETOOTH_REJECTED: '配对已取消或未得到确认。',
  BLUETOOTH_PROFILE_UNAVAILABLE: '音响的 A2DP 输出暂不可用。确认它已开机，并检查是否连接到其他设备。',
  RESOURCE_BUSY: '蓝牙正在处理另一项操作。请稍后重试。',
  TIMEOUT: '操作超时，请刷新状态后重试。',
  NETWORK: '与 Device 的连接中断。连接恢复后会自动刷新设备状态。',
};

let active;
let dialogAction;
const report = (message, failed = false) => {
  const node = element('feedback');
  node.textContent = message;
  node.hidden = !message;
  node.classList.toggle('error', failed);
};

class ControlError extends Error {
  constructor(code, message) {
    super(errors[code] || message || '蓝牙操作失败，请检查设备状态后重试。');
    this.code = code;
  }
}

function createClient(token) {
  const lifetime = new AbortController();
  return {
    close: () => lifetime.abort(),
    async call(capability, action, params = {}, options = {}) {
      let response;
      let result;
      try {
        response = await fetch('/v1/control', {
          method: 'POST',
          headers: {authorization: `Bearer ${token}`, 'content-type': 'application/json'},
          body: JSON.stringify({capability, action, params, timeout_ms: 5000, ...options}),
          cache: 'no-store',
          signal: AbortSignal.any([lifetime.signal, AbortSignal.timeout(8500)]),
        });
        result = await response.json();
      } catch {
        throw new ControlError('NETWORK');
      }
      if (!response.ok || result.status === 'failed') {
        throw new ControlError(response.status === 401 ? 'UNAUTHORIZED' : result.error?.code, result.error?.message);
      }
      return result.data;
    },
  };
}

function text(tag, value, className) {
  const node = document.createElement(tag);
  node.textContent = value;
  if (className) node.className = className;
  return node;
}

function button(label, action, address) {
  const node = text('button', label, action === 'forget' ? 'quiet danger' : 'quiet');
  node.type = 'button';
  node.dataset.key = `${action}:${address}`;
  node.addEventListener('click', () => handle(action, address));
  node.disabled = Boolean(active.busy);
  return node;
}

function deviceRow(device) {
  const row = document.createElement('li');
  row.className = 'device';
  const info = document.createElement('div');
  info.append(text('strong', device.name || device.address, 'name'));
  const signal = Number.isInteger(device.rssi) && !device.paired ? ` · ${device.rssi} dBm` : '';
  info.append(text('p', device.address + signal, 'detail'));
  const tags = document.createElement('div');
  tags.className = 'tags';
  const state = device.connected ? '已连接' : device.paired ? '未连接' : '待配对';
  tags.append(text('span', state, 'tag'));
  if (device.playable) tags.append(text('span', '可播放', 'tag'));
  else if (device.connected) {
    tags.append(text('span', device.playable === null ? '播放状态待确认' : '音频通道未就绪', 'tag'));
  } else if (device.audio_sink) tags.append(text('span', 'A2DP', 'tag'));
  info.append(tags);
  const actions = document.createElement('div');
  actions.className = 'actions';
  if (device.paired) {
    if (device.connected && device.playable === false) actions.append(button('连接音频', 'connect', device.address));
    actions.append(device.connected ? button('断开', 'disconnect', device.address)
      : button('连接', 'connect', device.address), button('忘记', 'forget', device.address));
  } else actions.append(button('配对并连接', 'pair', device.address));
  row.append(info, actions);
  return row;
}

function render(session) {
  const devices = session.inventory?.devices ?? [];
  const signature = JSON.stringify([devices, Boolean(session.busy)]);
  if (signature !== session.signature) {
    const focused = document.activeElement?.dataset.key ?? session.restoreFocus;
    const paired = devices.filter(device => device.paired);
    const nearby = session.scanned ? devices.filter(device => !device.paired).sort((a, b) =>
      Number(b.audio_sink) - Number(a.audio_sink) || (b.rssi ?? -128) - (a.rssi ?? -128)) : [];
    element('paired').replaceChildren(...paired.map(deviceRow));
    element('nearby').replaceChildren(...nearby.map(deviceRow));
    element('paired-empty').hidden = paired.length > 0;
    element('nearby-empty').hidden = nearby.length > 0;
    element('nearby-empty').textContent = session.scanned
      ? (session.busy === 'scan' ? '正在等待扫描结果…' : '没有找到新设备。确认音响已进入配对模式后重试。')
      : '扫描结果会显示在这里。';
    if (focused && !session.busy && !dialog.open) {
      const target = [...document.querySelectorAll('[data-key]')].find(node => node.dataset.key === focused);
      const address = focused.split(':').slice(1).join(':');
      const fallback = [...document.querySelectorAll('[data-key]')].find(node => node.dataset.key.endsWith(`:${address}`));
      (target || fallback || element('scan')).focus({preventScroll:true});
      session.restoreFocus = null;
    }
    session.signature = signature;
  }
  element('scan').textContent = session.busy === 'scan' ? '正在扫描…' : '扫描附近设备';
  element('scan').disabled = Boolean(session.busy);
  element('scan-progress').hidden = session.busy !== 'scan';
  element('adapter').textContent = session.inventory?.powered ? '蓝牙已开启' : '蓝牙未开启，扫描时将尝试开启。';
}

function closeDialog() {
  dialogAction = null;
  if (dialog.open) dialog.close();
  element('pin').value = '';
}

function openDialog({title, copy, code, pin, approve, dismiss, label = '确认', key}) {
  if (dialogAction?.key === key) return;
  closeDialog();
  dialogAction = {key, approve, dismiss};
  element('dialog-title').textContent = title;
  element('dialog-copy').textContent = copy;
  element('code').hidden = !code;
  element('code').textContent = code || '';
  element('pin-group').hidden = !pin;
  element('pin').required = Boolean(pin);
  element('pin').inputMode = pin === 'numeric' ? 'numeric' : 'text';
  element('pin').pattern = pin === 'numeric' ? '[0-9]{1,6}' : '[A-Za-z0-9]{1,16}';
  element('dialog-confirm').hidden = !approve;
  element('dialog-confirm').textContent = label;
  element('dialog-cancel').textContent = approve ? '取消' : '关闭';
  dialog.showModal();
  (pin ? element('pin') : element('dialog-cancel')).focus();
}

function handleChallenge(session, challenge) {
  if (!challenge) {
    if (dialogAction?.key?.startsWith('pair:')) closeDialog();
    session.handled = null;
    return;
  }
  if (session.busy !== 'pair' || challenge.address !== session.pairAddress || session.handled === challenge.id) return;
  const submit = async (accept, pin) => {
    element('dialog-confirm').disabled = true;
    element('dialog-cancel').disabled = true;
    try {
      await session.client.call('bluetooth', 'confirm', {challenge_id:challenge.id,accept,...(pin ? {pin} : {})});
      session.handled = challenge.id;
      closeDialog();
    } catch (error) {
      if (active === session) {
        const copy = element('dialog-copy');
        copy.textContent = error.message;
      }
    } finally {
      element('dialog-confirm').disabled = false;
      element('dialog-cancel').disabled = false;
    }
  };
  const display = challenge.kind === 'display';
  const pin = challenge.kind === 'pin' ? (challenge.code === 'numeric' ? 'numeric' : 'text') : undefined;
  openDialog({
    key: `pair:${challenge.id}`,
    title: display ? '在音响上输入验证码' : pin ? '输入音响的配对码' : '确认配对',
    copy: display ? '输入下面的验证码后，等待音响完成配对。'
      : pin ? '填写音响上显示的配对码。'
      : challenge.code ? '确认音响显示同一个号码后继续。' : '确认与当前选中的音响配对。',
    code: pin ? null : challenge.code,
    pin,
    approve: display ? null : value => submit(true, value),
    dismiss: display ? () => { session.handled = challenge.id; closeDialog(); } : () => submit(false),
    label: '确认配对',
  });
}

const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

async function refresh(session) {
  const inventory = await session.client.call('bluetooth', 'list');
  if (active !== session) return;
  session.inventory = inventory;
  render(session);
  handleChallenge(session, inventory.challenge);
}

async function watch(session) {
  while (active === session) {
    await wait(session.busy ? 750 : 2200);
    if (active !== session || (document.hidden && !session.busy)) continue;
    try {
      await refresh(session);
      if (session.offline) report('连接已恢复。');
      session.offline = false;
    } catch (error) {
      if (!session.offline && active === session) report(error.message, true);
      session.offline = true;
    }
  }
}

async function execute(session, action, address) {
  const { operation_id: id } = await session.client.call('bluetooth', action, address ? {address} : {},
    {wait:'accepted',timeout_ms: action === 'scan' ? 18000 : 55000});
  const deadline = performance.now() + 62000;
  while (active === session && performance.now() < deadline) {
    const operation = await session.client.call('operation', 'get', {operation_id:id});
    if (operation?.status === 'completed') return;
    if (operation?.status === 'failed') throw new ControlError(operation.error?.code, operation.error?.message);
    await wait(420);
  }
  throw new ControlError('TIMEOUT');
}

async function handle(action, address, confirmed = false) {
  const session = active;
  if (!session || session.busy) return;
  const device = session.inventory.devices.find(item => item.address === address);
  if (action === 'forget' && !confirmed) {
    openDialog({
      key:'forget',
      title:'忘记设备？',
      copy:`「${device?.name || address}」的配对记录将被删除，下次使用需要重新配对。`,
      approve: () => { closeDialog(); void handle(action, address, true); },
      dismiss: closeDialog,
      label:'忘记设备',
    });
    return;
  }
  session.restoreFocus = document.activeElement?.dataset.key;
  session.busy = action;
  session.pairAddress = action === 'pair' ? address : null;
  if (action === 'scan') session.scanned = true;
  report(labels[action][0]);
  render(session);
  let pairingComplete = false;
  try {
    await execute(session, action, address);
    if (action === 'pair' && active === session) {
      pairingComplete = true;
      closeDialog();
      report('配对成功，正在连接音频…');
      await execute(session, 'connect', address);
    }
    if (active === session) report(labels[action][1]);
  } catch (error) {
    if (active === session) report(pairingComplete ? `已配对。连接失败：${error.message}` : error.message, true);
  } finally {
    if (active === session) {
      if (dialogAction?.key?.startsWith('pair:')) closeDialog();
      session.busy = null;
      session.pairAddress = null;
      try { await refresh(session); } catch { render(session); }
    }
  }
}

element('login').addEventListener('submit', async event => {
  event.preventDefault();
  const token = element('token').value.trim();
  if (!token) return;
  const submit = event.target.querySelector('button');
  submit.disabled = true;
  const session = {client:createClient(token), inventory:null};
  active = session;
  report('正在读取蓝牙状态…');
  try {
    await refresh(session);
    element('token').value = '';
    element('login').hidden = true;
    element('panel').hidden = false;
    element('logout').hidden = false;
    element('scan').focus();
    report('');
    void watch(session);
  } catch (error) {
    session.client.close();
    active = null;
    report(error.message, true);
    element('token').focus();
  } finally {
    submit.disabled = false;
  }
});

element('scan').addEventListener('click', () => { void handle('scan'); });
element('logout').addEventListener('click', () => {
  active?.client.close();
  active = null;
  closeDialog();
  element('panel').hidden = true;
  element('logout').hidden = true;
  element('login').hidden = false;
  element('adapter').textContent = '连接到设备后可以管理蓝牙输出。';
  element('token').focus();
  report('');
});
element('dialog-form').addEventListener('submit', event => {
  event.preventDefault();
  void dialogAction?.approve?.(element('pin').value);
});
element('dialog-cancel').addEventListener('click', () => { void dialogAction?.dismiss?.(); });
dialog.addEventListener('cancel', event => {
  event.preventDefault();
  void dialogAction?.dismiss?.();
});
