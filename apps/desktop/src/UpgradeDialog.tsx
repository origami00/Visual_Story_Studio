import { useState } from 'react'
import { Dialog } from './UI'
import type { UpgradeInfo } from './native'
import type { Writer } from './useWriter'

export function UpgradeDialog({writer, info}: {writer:Writer; info:UpgradeInfo}) {
  const [confirmed,confirm] = useState(false)
  const busy = !!writer.busy
  return <Dialog title="升级开发项目" close={writer.dismissUpgrade} busy={busy}>
    <div className="upgrade-info">
      <p>《{info.title}》需要从 SQLite {String(info.from).padStart(3,'0')} 升级到 {String(info.to).padStart(3,'0')} 才能在此版继续编辑。</p>
      <p className="upgrade-path">{info.path}</p>
      <p>数据库约 {(info.bytes / (1024*1024)).toFixed(2)} MiB。升级前会校验本机登记并在项目目录的 backups/pre-migration 中创建独立数据库备份。请先保留完整的项目文件夹和本机登记。</p>
      <p>升级后旧版无法打开此项目。每一步分别提交并核对完整性。若中途停止，请保留现场和备份，重新打开后按实际版本继续。</p>
      <label><input type="checkbox" checked={confirmed} disabled={busy}
        onChange={e=>confirm(e.currentTarget.checked)}/>我已核对目录和版本，确认升级这个开发项目</label>
      {busy && <p role="status">{writer.busy}…</p>}
      <div className="actions">
        <button disabled={busy} onClick={writer.dismissUpgrade}>暂不升级</button>
        <button className="primary" disabled={!confirmed || busy} onClick={()=>void writer.applyUpgrade()}>备份并升级</button>
      </div>
    </div>
  </Dialog>
}
