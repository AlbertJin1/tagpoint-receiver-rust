// Runs the real exe with --console in a temporary folder and talks to it the
// way the TagPoint app does. Usage: node tests/e2e.mjs [path to TagPointTray.exe]
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import dgram from 'node:dgram'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/TagPointTray.exe')
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'tagpoint-e2e-'))
const uploads = path.join(root, 'uploads')
const [HTTP, UDP] = [45050, 45235]
fs.writeFileSync(path.join(root, 'config.json'), JSON.stringify({
  pc_name: 'E2E PC', upload_dir: uploads, http_port: HTTP, udp_port: UDP,
}))

const base = `http://127.0.0.1:${HTTP}`
const start = () => spawn(exe, ['--console', '--data-dir', root], { stdio: 'ignore' })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const read = (name) => fs.readFileSync(path.join(uploads, name), 'utf8')

async function send(name, body, device, extra = {}) {
  const form = new FormData()
  if (extra.deviceFirst) form.append('device_name', device)
  form.append(extra.field ?? 'file', new Blob([body]), name)
  if (device && !extra.deviceFirst) form.append('device_name', device)
  const res = await fetch(`${base}/upload`, { method: 'POST', body: form })
  return { status: res.status, cors: res.headers.get('access-control-allow-origin'), json: await res.json() }
}

const tests = {
  async ping() {
    const res = await fetch(`${base}/ping`)
    assert.deepEqual(await res.json(), { status: 'ok', name: 'E2E PC' })
    assert.equal(res.headers.get('access-control-allow-origin'), '*')
  },
  async 'CORS preflight'() {
    const res = await fetch(`${base}/upload`, { method: 'OPTIONS' })
    assert.equal(res.status, 204)
    assert.equal(res.headers.get('access-control-allow-methods'), 'GET, POST, OPTIONS')
  },
  async 'upload, check_filename and no overwriting'() {
    const first = await send('EAN001.csv', 'one', 'Till 1')
    assert.deepEqual(first.json, { status: 'ok', saved_as: path.join(uploads, 'EAN001.csv') })
    const second = await send('EAN001.csv', 'two', 'Till 1', { deviceFirst: true })
    assert.equal(second.json.saved_as, path.join(uploads, 'EAN001_1.csv'))
    assert.deepEqual([read('EAN001.csv'), read('EAN001_1.csv')], ['one', 'two'])
    const check = async (q) => (await fetch(`${base}/check_filename${q}`)).json()
    assert.deepEqual(await check('?filename=EAN001.csv'), { exists: true })
    assert.deepEqual(await check('?filename=nope.csv'), { exists: false })
    assert.deepEqual(await check(''), { error: 'filename query param is required' })
  },
  async '20 simultaneous uploads of one name all survive'() {
    const bodies = Array.from({ length: 20 }, (_, i) => `body-${i}`)
    const results = await Promise.all(bodies.map((b) => send('same.txt', b, 'Till 2')))
    const saved = results.map((r) => fs.readFileSync(r.json.saved_as, 'utf8'))
    assert.deepEqual(saved, bodies)
  },
  async 'paths are stripped'() {
    const { json } = await send('..\\..\\escape.txt', 'x', 'd')
    assert.equal(path.dirname(json.saved_as), uploads)
    assert.ok(!fs.existsSync(path.join(root, '..', 'escape.txt')))
  },
  async 'bad requests get the same errors as before'() {
    const missing = { error: "no file field named 'file' in request" }
    assert.deepEqual((await send('a.txt', 'x', 'd', { field: 'other' })).json, missing)
    const empty = await send('empty.txt', '', 'd')
    assert.deepEqual([empty.status, empty.json], [400, missing])
    const plain = await fetch(`${base}/upload`, { method: 'POST', body: 'hello' })
    assert.deepEqual([plain.status, await plain.json()], [400, missing])
  },
  async 'a 20 MB file arrives intact'() {
    const body = Buffer.alloc(20 * 1024 * 1024, 'tagpoint')
    const { json } = await send('big.csv', body, 'd')
    assert.ok(fs.readFileSync(json.saved_as).equals(body))
  },
  async 'an interrupted upload leaves nothing behind'() {
    const socket = net.connect(HTTP, '127.0.0.1')
    socket.on('error', () => {})
    socket.write('POST /upload HTTP/1.1\r\nHost: x\r\nContent-Type: multipart/form-data; boundary=B\r\n' +
      'Content-Length: 5000\r\n\r\n--B\r\nContent-Disposition: form-data; name="file"; filename="cut.csv"\r\n\r\npartial')
    await sleep(300)
    socket.destroy()
    await sleep(300)
    const left = fs.readdirSync(uploads).filter((f) => f.startsWith('cut') || f.endsWith('.part'))
    assert.deepEqual(left, [])
  },
  async 'UDP discovery'() {
    const socket = dgram.createSocket('udp4')
    const reply = await new Promise((resolve, reject) => {
      setTimeout(() => reject(new Error('no discovery reply')), 3000).unref()
      socket.on('message', (m) => resolve(JSON.parse(m)))
      socket.send('something else', UDP, '127.0.0.1')
      socket.send('TAGPOINT_DISCOVER\n', UDP, '127.0.0.1')
    }).finally(() => socket.close())
    assert.equal(reply.type, 'TAGPOINT_RECEIVER')
    assert.equal(reply.name, 'E2E PC')
    assert.equal(reply.http_port, HTTP)
    assert.ok(Array.isArray(reply.ips) && reply.ips.length && reply.ip)
  },
  async 'logs and history'() {
    const log = fs.readFileSync(path.join(root, 'tagpoint_service.log'), 'utf8')
    for (const part of ['[START]', '[FILE]  Received a file from "Till 1": EAN001_1.csv', '[FOUND]', '[WARN]'])
      assert.ok(log.includes(part), `missing ${part}`)
    const history = fs.readFileSync(path.join(root, 'received.jsonl'), 'utf8').trim().split(/\r?\n/).map(JSON.parse)
    assert.equal(history[0].name, 'EAN001.csv')
    assert.equal(history[0].size, 3)
    assert.ok(fs.readdirSync(path.join(root, 'Logs')).some((f) => f.startsWith('service_')))
  },
  async 'a second copy on the same port exits with an error'() {
    const code = await new Promise((resolve) => start().on('exit', resolve))
    assert.equal(code, 1)
    assert.match(fs.readFileSync(path.join(root, 'tagpoint_service.log'), 'utf8'), /port 45050 is unavailable/)
  },
}

const server = start()
let failed = 0
try {
  for (let i = 0; ; i++) {
    if (await fetch(`${base}/ping`).then(() => true, () => false)) break
    assert.ok(i < 50, 'the receiver did not start')
    await sleep(100)
  }
  for (const [name, test] of Object.entries(tests)) {
    try {
      await test()
      console.log(`ok    ${name}`)
    } catch (e) {
      failed++
      console.log(`FAIL  ${name}\n      ${e.message}`)
    }
  }
} finally {
  server.kill()
  await sleep(200)
  fs.rmSync(root, { recursive: true, force: true })
}
console.log(failed ? `${failed} failed` : 'all passed')
process.exit(failed ? 1 : 0)
