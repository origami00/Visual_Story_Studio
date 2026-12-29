import { useLayoutEffect, useRef, useState } from 'react'
import { Dialog } from './UI'
import type { UpgradeInfo } from './native'
import type { Writer } from './useWriter'

export function UpgradeDialog({writer, info}: {writer:Writer; info:UpgradeInfo}) {
  const [reviewed, confirm] = useState<UpgradeInfo>()
  const checkbox = useRef<HTMLInputElement>(null)
  const confirmed = reviewed === info
  const busy = !!writer.busy
  useLayoutEffect(() => {
    // Opening may still be finishing when the dialog first mounts.
    if (!busy) checkbox.current?.focus()
  }, [busy, info])
  return <Dialog title="升级项目" close={writer.dismissUpgrade} busy={busy}>
    <div className="upgrade-info">
      <p>《{info.title}》的项目格式需要从 {String(info.from).padStart(3,'0')} 升级到 {String(info.to).padStart(3,'0')} 才能在此版继续编辑。</p>
      <p className="upgrade-path" dir="ltr">{info.path}</p>
      <p>数据库约 {(info.bytes / (1024*1024)).toFixed(2)} MiB。升级前会校验本机登记并在项目目录的 backups/pre-migration 中创建独立数据库备份。请先保留完整的项目文件夹和本机登记。</p>
      <p>升级后旧版无法打开此项目。每一步分别提交并核对完整性。若中途停止，请保留现场和备份，重新打开后按实际版本继续。</p>
      <label><input ref={checkbox} type="checkbox" checked={confirmed} disabled={busy}
        onChange={e=>confirm(e.currentTarget.checked ? info : undefined)}/>我已核对目录和版本，确认升级这个项目</label>
      {busy && <p role="status">{writer.busy}…</p>}
      <div className="actions">
        <button disabled={busy} onClick={writer.dismissUpgrade}>暂不升级</button>
        <button className="primary" disabled={!confirmed || busy} onClick={()=>void writer.applyUpgrade()}>备份并升级</button>
      </div>
    </div>
  </Dialog>
}
