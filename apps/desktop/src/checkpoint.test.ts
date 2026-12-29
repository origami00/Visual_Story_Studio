import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { Autosave, type RecoveryState } from './autosave'

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { vi.useRealTimers() })

function session() {
  const write = vi.fn(async (_: string, revision: number, _key: string) => revision + 1)
  const buffer = vi.fn(async (_: string, _revision: number, _key: string) => {})
  const notify = vi.fn((_state: RecoveryState) => {})
  const check = vi.fn(async () => false)
  const saver = new Autosave('原始🌊', 7, write, () => {}, check, 650, {write: buffer, notify})
  return { saver, write, buffer, notify, check }
}

it('stages completed Chinese text during a long burst, then drains a single idle save', async () => {
  const {saver,write,buffer,notify} = session()
  let text = '原始🌊'
  for (const ch of '　潮水退去，桅杆还在轻轻晃动。') {
    text += ch
    saver.change(text)
    await vi.advanceTimersByTimeAsync(70)
  }
  await vi.advanceTimersByTimeAsync(200)
  expect(buffer.mock.calls.length).toBeGreaterThan(1)
  expect(buffer.mock.calls.length).toBeLessThan([...text].length)
  expect(buffer).toHaveBeenLastCalledWith(text, 7, expect.any(String))
  expect(notify).toHaveBeenLastCalledWith({ length:text.length })
  expect(write).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(800)
  expect(write).toHaveBeenCalledExactlyOnceWith(text, 7, expect.any(String))
  expect(saver.state).toEqual({status:'clean',revision:8})
  expect(notify).toHaveBeenLastCalledWith(null)
})

it('never writes an unconfirmed composition into SQLite', async () => {
  const {saver,write,buffer} = session()
  saver.change('潮')
  saver.setComposing(true)
  saver.change('潮shui')
  await vi.advanceTimersByTimeAsync(4000)
  expect(buffer).not.toHaveBeenCalled()
  expect(write).not.toHaveBeenCalled()
  expect(await saver.flush()).toBe(false)
  saver.change('潮水')
  saver.setComposing(false)
  await vi.advanceTimersByTimeAsync(200)
  expect(buffer).toHaveBeenCalledExactlyOnceWith('潮水', 7, expect.any(String))
  expect(await saver.flush()).toBe(true)
  expect(write).toHaveBeenCalledExactlyOnceWith('潮水', 7, expect.any(String))
})

it('waits for an in-flight stage before saving a newer text, even on concurrent exit and Ctrl+S', async () => {
  const {saver,write,buffer} = session()
  let release!:()=>void
  buffer.mockImplementationOnce(() => new Promise<void>(resolve => { release=resolve }))
  saver.change('旧暂存')
  await vi.advanceTimersByTimeAsync(200)
  saver.change('最后一句')
  const first=saver.flush(), second=saver.flush()
  expect(write).not.toHaveBeenCalled()
  release()
  expect(await Promise.all([first,second])).toEqual([true,true])
  await vi.runAllTimersAsync()
  expect(write).toHaveBeenCalledExactlyOnceWith('最后一句', 7, expect.any(String))
  expect(buffer).toHaveBeenCalledTimes(1)
})

it('retires a stale recovery buffer when undo returns to the disk version', async () => {
  const {saver,write,buffer}=session()
  saver.change('会被撤回')
  await vi.advanceTimersByTimeAsync(210)
  saver.change('原始🌊')
  expect(saver.state.status).not.toBe('clean')
  expect(await saver.flush()).toBe(true)
  expect(buffer.mock.calls.map(([text])=>text)).toEqual(['会被撤回','原始🌊'])
  expect(write).not.toHaveBeenCalled()
  expect(saver.state).toEqual({status:'clean',revision:7})
})

it('an unavailable checkpoint never blocks a real save, but unresolved retirement blocks close', async () => {
  const {saver,buffer,notify,write}=session()
  buffer.mockRejectedValueOnce('PROJECT_BUSY')
  saver.change('锁住了')
  await vi.advanceTimersByTimeAsync(200)
  expect(notify).toHaveBeenLastCalledWith({error:'PROJECT_BUSY'})
  expect(await saver.flush()).toBe(true)
  expect(write).toHaveBeenCalledTimes(1)
  saver.change('暂存')
  await vi.advanceTimersByTimeAsync(200)
  saver.change('锁住了')
  buffer.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.flush()).toBe(false)
  expect(saver.state.status).toBe('error')
  expect(await saver.flush()).toBe(true)
  expect(write).toHaveBeenCalledTimes(1)
  expect(saver.state).toEqual({status:'clean',revision:8})
})

it('settles an ambiguous write receipt before touching its backup or a new revision', async () => {
  const {saver,write,check,buffer}=session()
  saver.change('提交结果不明')
  await vi.advanceTimersByTimeAsync(200)
  write.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
  expect(await saver.flush()).toBe(false)
  saver.change('回执丢失后继续')
  await vi.advanceTimersByTimeAsync(300)
  expect(buffer).toHaveBeenCalledTimes(1)
  check.mockResolvedValueOnce(true)
  expect(await saver.flush()).toBe(true)
  expect(check).toHaveBeenCalledTimes(1)
  expect(write).toHaveBeenLastCalledWith('回执丢失后继续',8,expect.any(String))
  expect(saver.state).toEqual({status:'clean',revision:9})
})

it('disposed editors cannot publish late checkpoint notices into the next chapter', async () => {
  const {saver,buffer,notify,write}=session()
  let resolve!:()=>void
  buffer.mockImplementationOnce(()=>new Promise<void>(done=>{resolve=done}))
  saver.change('上一章')
  await vi.advanceTimersByTimeAsync(300)
  saver.dispose()
  notify.mockClear()
  resolve()
  await vi.runAllTimersAsync()
  expect(notify).not.toHaveBeenCalled()
  expect(write).not.toHaveBeenCalled()
})

it('explicit discard waits for the active stage and only retires its matching draft', async () => {
  const {saver,buffer,write}=session()
  let release!:()=>void
  buffer.mockImplementationOnce(()=>new Promise<void>(resolve=>{release=resolve}))
  saver.change('不需要的暂存')
  await vi.advanceTimersByTimeAsync(200)
  const leaving=saver.abandon()
  release()
  expect(await leaving).toBe(true)
  expect(buffer.mock.calls.map(([text,revision])=>[text,revision])).toEqual([['不需要的暂存',7],['原始🌊',7]])
  await vi.runAllTimersAsync()
  expect(write).not.toHaveBeenCalled()
})

it('reports an unresolved draft on discard under a persistent disk lock', async () => {
  const {saver,buffer,write}=session()
  saver.change('仍可对照')
  await vi.advanceTimersByTimeAsync(200)
  buffer.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.abandon()).toBe(false)
  expect(write).not.toHaveBeenCalled()
})

it.each(['PROJECT_BUSY', 'MIGRATION_SQL_FAILED'])(
  'keeps the last confirmed edit recoverable after an immediate close fails with %s', async error => {
    const {saver, write, buffer, notify} = session()
    const latest = '原始🌊\n\n她没有上船。'
    saver.change(latest)
    write.mockRejectedValueOnce(error)
    expect(await saver.flushForExit()).toBe(false)
    await vi.runAllTimersAsync()
    expect(buffer).not.toHaveBeenCalled()
    saver.cancelExit()
    await vi.runAllTimersAsync()
    expect(buffer).toHaveBeenCalledExactlyOnceWith(latest, 7, expect.any(String))
    expect(notify).toHaveBeenLastCalledWith({length: latest.length})
    expect(write).toHaveBeenCalledTimes(1)
    expect(saver.state).toEqual({status: 'error', revision: 7, error})

    expect(await saver.flushForExit()).toBe(true)
    expect(write).toHaveBeenLastCalledWith(latest, 7, expect.any(String))
    expect(saver.state).toEqual({status: 'clean', revision: 8})
    expect(notify).toHaveBeenLastCalledWith(null)
  },
)

it.each(['MIGRATION_COMMIT_UNKNOWN', 'REVISION_CONFLICT', 'transport', 'discard', 'dispose'])(
  'does not stage an unacknowledged or discarded immediate-close draft after %s', async mode => {
    const {saver, write, buffer, check} = session()
    saver.change('不应擅自暂存')
    write.mockRejectedValueOnce(['discard','dispose'].includes(mode) ? 'PROJECT_BUSY' : mode)
    expect(await saver.flushForExit()).toBe(false)
    if (mode === 'discard') expect(await saver.abandon()).toBe(true)
    if (mode === 'dispose') saver.dispose()
    saver.cancelExit()
    await vi.runAllTimersAsync()
    expect(buffer).not.toHaveBeenCalled()
    expect(write).toHaveBeenCalledTimes(1)
    expect(check).not.toHaveBeenCalled()
  },
)

it('restages the latest edit even when an older checkpoint exists or its write may have failed', async () => {
  const {saver, write, buffer, notify} = session()
  saver.change('较早的暂存')
  await vi.advanceTimersByTimeAsync(200)
  expect(notify).toHaveBeenLastCalledWith({length: '较早的暂存'.length})
  saver.change('最新的完整正文')
  write.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.flushForExit()).toBe(false)
  buffer.mockRejectedValueOnce('PROJECT_BUSY')
  saver.cancelExit()
  await vi.runAllTimersAsync()
  expect(notify).toHaveBeenLastCalledWith({error: 'PROJECT_BUSY'})
  expect(saver.state.status).toBe('error')
  write.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.flushForExit()).toBe(false)
  saver.cancelExit()
  await vi.runAllTimersAsync()
  expect(buffer).toHaveBeenLastCalledWith('最新的完整正文', 7, expect.any(String))
  expect(notify).toHaveBeenLastCalledWith({length: '最新的完整正文'.length})
  expect(write).toHaveBeenCalledTimes(2)
  expect(saver.state.status).toBe('error')
})

it('withdraws checkpoint confirmation after a lost save reply and verifies before retiring it', async () => {
  const {saver, write, buffer, notify, check} = session()
  saver.change('可能已提交')
  await vi.advanceTimersByTimeAsync(200)
  expect(notify).toHaveBeenLastCalledWith({length: '可能已提交'.length})
  write.mockRejectedValueOnce('MIGRATION_COMMIT_UNKNOWN')
  expect(await saver.flushForExit()).toBe(false)
  expect(notify).toHaveBeenLastCalledWith(null)
  saver.cancelExit()
  await vi.runAllTimersAsync()
  expect(buffer).toHaveBeenCalledTimes(1)
  saver.change('原始🌊')
  check.mockResolvedValueOnce(false)
  expect(await saver.flushForExit()).toBe(true)
  expect(check).toHaveBeenCalledTimes(1)
  expect(buffer).toHaveBeenLastCalledWith('原始🌊', 7, expect.any(String))
  expect(write).toHaveBeenCalledTimes(1)
  expect(saver.state).toEqual({status: 'clean', revision: 7})
})

it.each(['PROJECT_BUSY', 'MIGRATION_SQL_FAILED'])(
  'restores a cancelled checkpoint after an immediate non-exit save is refused with %s', async error => {
    const {saver, write, buffer, notify} = session()
    const latest = '按下保存前的最后一句。'
    saver.change(latest)
    write.mockRejectedValueOnce(error)
    expect(await saver.flush()).toBe(false)
    await vi.runAllTimersAsync()
    expect(buffer).toHaveBeenCalledExactlyOnceWith(latest, 7, expect.any(String))
    expect(notify).toHaveBeenLastCalledWith({length: latest.length})
    expect(saver.state).toEqual({status: 'error', revision: 7, error})
    expect(write).toHaveBeenCalledTimes(1)

    write.mockRejectedValueOnce(error)
    expect(await saver.flush()).toBe(false)
    await vi.runAllTimersAsync()
    expect(buffer).toHaveBeenCalledTimes(1)
    expect(write).toHaveBeenCalledTimes(2)
    expect(await saver.flush()).toBe(true)
    expect(write).toHaveBeenLastCalledWith(latest, 7, expect.any(String))
    expect(saver.state).toEqual({status: 'clean', revision: 8})
  },
)

it('holds the pending fallback while a second failed attempt is waiting for a close decision', async () => {
  const {saver, write, buffer} = session()
  saver.change('关窗前的最后一句。')
  write.mockRejectedValue('PROJECT_BUSY')
  expect(await saver.flush()).toBe(false)
  expect(await saver.flushForExit()).toBe(false)
  await vi.runAllTimersAsync()
  expect(buffer).not.toHaveBeenCalled()
  saver.cancelExit()
  await vi.runAllTimersAsync()
  expect(buffer).toHaveBeenCalledExactlyOnceWith('关窗前的最后一句。', 7, expect.any(String))
  expect(write).toHaveBeenCalledTimes(2)
})

it('lets a successful manual retry cancel its pending fallback', async () => {
  const {saver, write, buffer} = session()
  saver.change('立刻重试')
  write.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.flush()).toBe(false)
  expect(await saver.flush()).toBe(true)
  await vi.runAllTimersAsync()
  expect(buffer).not.toHaveBeenCalled()
  expect(write).toHaveBeenCalledTimes(2)
  expect(saver.state).toEqual({status: 'clean', revision: 8})
})

it.each(['ordinary', 'manual rejection', 'cancelled exit'])(
  'cancels the unneeded %s checkpoint if undo restores disk text before it runs', async mode => {
    const {saver, write, buffer} = session()
    saver.change('撤回这句')
    write.mockRejectedValueOnce('PROJECT_BUSY')
    buffer.mockRejectedValue('PROJECT_BUSY')
    if (mode === 'manual rejection') expect(await saver.flush()).toBe(false)
    if (mode === 'cancelled exit') {
      expect(await saver.flushForExit()).toBe(false)
      saver.cancelExit()
    }
    saver.change('原始🌊')
    await vi.runAllTimersAsync()
    expect(buffer).not.toHaveBeenCalled()
    expect(saver.state).toEqual({status: 'clean', revision: 7})
    expect(await saver.flushForExit()).toBe(true)
    expect(write).toHaveBeenCalledTimes(mode === 'ordinary' ? 0 : 1)
  },
)

it.each(['PROJECT_BUSY', 'MIGRATION_SQL_FAILED', 'MIGRATION_COMMIT_UNKNOWN'])(
  'keeps an unchanged %s failure on manual retry across cancelled IME sessions', async error => {
    const {saver, write, check, buffer, notify} = session()
    const failed = '没有上船。'
    saver.change(failed)
    write.mockRejectedValueOnce(error)
    expect(await saver.flushForExit()).toBe(false)
    saver.cancelExit()
    await vi.runAllTimersAsync()
    const definite = error !== 'MIGRATION_COMMIT_UNKNOWN'
    expect(buffer).toHaveBeenCalledTimes(definite ? 1 : 0)

    for (const temporary of ['', '没有上船。chuan']) {
      saver.setComposing(true)
      if (temporary) {
        saver.change(temporary)
        saver.change(failed)
      }
      saver.setComposing(false)
      await vi.runAllTimersAsync()
      expect(saver.state).toEqual({status: 'error', revision: 7, error})
      expect(buffer).toHaveBeenCalledTimes(definite ? 1 : 0)
      expect(write).toHaveBeenCalledTimes(1)
      expect(check).not.toHaveBeenCalled()
      if (definite) expect(notify).toHaveBeenLastCalledWith({length: failed.length})
    }

    saver.setComposing(true)
    saver.change('没有上船。后来她回家了。')
    saver.setComposing(false)
    await vi.runAllTimersAsync()
    expect(check).toHaveBeenCalledTimes(definite ? 0 : 1)
    expect(write).toHaveBeenCalledTimes(2)
    expect(write).toHaveBeenLastCalledWith('没有上船。后来她回家了。', 7, expect.any(String))
    expect(saver.state).toEqual({status: 'clean', revision: 8})
  },
)

it('resumes the interrupted fallback but not a failed save when composition is cancelled', async () => {
  const {saver, write, buffer} = session()
  saver.change('没有上船。')
  write.mockRejectedValueOnce('PROJECT_BUSY')
  expect(await saver.flush()).toBe(false)
  saver.setComposing(true)
  saver.change('没有上船。chuan')
  await vi.runAllTimersAsync()
  expect(buffer).not.toHaveBeenCalled()
  saver.change('没有上船。')
  saver.setComposing(false)
  await vi.runAllTimersAsync()
  expect(buffer).toHaveBeenCalledExactlyOnceWith('没有上船。', 7, expect.any(String))
  expect(write).toHaveBeenCalledTimes(1)
  expect(saver.state).toEqual({status: 'error', revision: 7, error: 'PROJECT_BUSY'})
  expect(await saver.flush()).toBe(true)
  expect(write).toHaveBeenCalledTimes(2)
})

it.each([false, {}, 'MIGRATION_COMMIT_UNKNOWN'])(
  'does not confirm an invalid checkpoint, retirement or discard reply %j', async invalid => {
    const {saver, write, buffer, notify} = session()
    buffer.mockResolvedValue(invalid as unknown as void)
    saver.change('必须可核对的恢复稿')
    await vi.advanceTimersByTimeAsync(180)
    expect(notify).toHaveBeenLastCalledWith({error: 'MIGRATION_COMMIT_UNKNOWN'})
    saver.change('原始🌊')
    expect(await saver.flushForExit()).toBe(false)
    expect(saver.state).toEqual({status: 'error', revision: 7, error: 'MIGRATION_COMMIT_UNKNOWN'})
    expect(await saver.abandon()).toBe(false)
    expect(write).not.toHaveBeenCalled()
    buffer.mockResolvedValueOnce(null as unknown as void)
    expect(await saver.abandon()).toBe(true)
  },
)
