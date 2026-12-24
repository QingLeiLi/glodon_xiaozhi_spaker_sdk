import { readFile, writeFile, mkdir, chmod } from 'node:fs/promises';
import { dirname, resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { pbkdf2Sync } from 'node:crypto';
import { parseArgs } from 'node:util';
import { parseEnv } from '../../shared/env.mjs';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../..');
const { values } = parseArgs({options:{settings:{type:'string'},output:{type:'string'}}});
const settings=resolve(values.settings||join(root,'settings.env'));
const env={...parseEnv(await readFile(join(root,'settings.env.example'),'utf8')),...parseEnv(await readFile(settings,'utf8'))};
const token=env.RK3308_DEVICE_TOKEN||env.XIAOAI_DEVICE_TOKEN;
if(!/^[A-Za-z0-9_-]{16,}$/.test(token??''))throw new Error('Set a fixed 16+ character RK3308_DEVICE_TOKEN or XIAOAI_DEVICE_TOKEN in settings.env');
if(!Number.isInteger(Number(env.DEVICE_PORT))||Number(env.DEVICE_PORT)<1||Number(env.DEVICE_PORT)>65535)throw new Error('Invalid DEVICE_PORT');
const folder=values.output ? resolve(values.output) : join(root,'dist/rk3308-provision');
await mkdir(folder,{recursive:true,mode:0o700});
await chmod(folder,0o700);
await mkdir(join(folder,'device'),{recursive:true,mode:0o700});
const config=JSON.parse(await readFile(join(root,'projects/xiaoai-device/profiles/rk3308.json'),'utf8'));
config.http={listen:`${env.DEVICE_LISTEN_HOST}:${env.DEVICE_PORT}`,token};
const devicePath=join(folder,'device/device.json');
await writeFile(devicePath,JSON.stringify(config,null,2)+'\n',{mode:0o600});await chmod(devicePath,0o600);
if(env.RK3308_WIFI_SSID){
  const ssid=Buffer.from(env.RK3308_WIFI_SSID),password=env.RK3308_WIFI_PASSWORD||'';
  if(ssid.length<1||ssid.length>32)throw new Error('Wi-Fi SSID must contain 1..32 UTF-8 bytes');
  let psk;
  if(/^[0-9a-f]{64}$/i.test(password))psk=password.toLowerCase();
  else{
    if(Buffer.byteLength(password)<8||Buffer.byteLength(password)>63)throw new Error('Wi-Fi password must contain 8..63 UTF-8 bytes or 64 hexadecimal PSK digits');
    psk=pbkdf2Sync(password,ssid,4096,32,'sha1').toString('hex');
  }
  await mkdir(join(folder,'network'),{recursive:true,mode:0o700});
  const path=join(folder,'network/wpa_supplicant.conf');
  await writeFile(path,`country=CN\nctrl_interface=/tmp/xiaoai/network/wpa-control\nupdate_config=0\nnetwork={\n    ssid=${ssid.toString('hex')}\n    psk=${psk}\n}\n`,{mode:0o600});await chmod(path,0o600);
}else{
  const {rm}=await import('node:fs/promises');
  await rm(join(folder,'network/wpa_supplicant.conf'),{force:true});
}
if (!values.output) await writeFile(join(folder,'apply.sh'),`#!/bin/sh
set -eu
umask 077
[ "$(id -u)" = 0 ] || { echo 'Run as root through USB ADB'; exit 1; }
awk '$2 == "/userdata" {found=1} END {exit !found}' /proc/mounts || { echo '/userdata is not mounted'; exit 1; }
chmod 700 /userdata/xiaoai /userdata/xiaoai/device
chmod 600 /userdata/xiaoai/device/device.json
if [ -s /userdata/xiaoai/network/wpa_supplicant.conf ]; then
  chmod 700 /userdata/xiaoai/network
  chmod 600 /userdata/xiaoai/network/wpa_supplicant.conf
  sh /etc/init.d/S42xiaoai-network restart
fi
sh /etc/init.d/S80xiaoai-device restart
`,{mode:0o700});
console.log('Prepared '+folder+'; contains private configuration. No credentials were printed.');
