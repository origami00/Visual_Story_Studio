import { Icon } from '../Icons'
import type { Report } from './api'

const summary = {
  ok: '校验通过', partial: '容量统计不完整', missing: '未找到目录', inaccessible: '暂时无法访问',
  identityMismatch: '项目身份不符', invalidPackage: '项目标识异常', verificationFailed: '校验未通过',
}

export function bytes(amount: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB']
  const index = amount === 0 ? 0 : Math.min(units.length - 1, Math.floor(Math.log2(amount) / 10))
  return (amount / 1024 ** index).toLocaleString('zh-CN', { maximumFractionDigits: 2 }) + ' ' + units[index]
}

export type Result = { report: Report; at: number } | { error: string }

export function Diagnostic({ result, pending }: { result?: Result; pending: boolean }) {
  if (pending) return <p role="status" className="pc-hint">正在核对本机登记、数据库和目录容量…</p>
  if (!result) return <p className="pc-hint">点击诊断后才会读取此项目，检查项目身份、数据库完整性和目录容量。检查不会升级项目。</p>
  if ('error' in result) return <p role="alert" className="pc-warning">{result.error}</p>
  const { report: r, at } = result
  return <section aria-label="诊断报告" className="pc-report" aria-live="polite">
    <div className="pc-line">
      <strong className={r.status === 'ok' ? 'pc-good' : 'pc-warning'}>
        <Icon name={r.status === 'ok' ? 'checkCircle' : 'warning'} size={15}/>{summary[r.status]}
      </strong>
      <time dateTime={new Date(at).toISOString()} title={new Date(at).toLocaleString('zh-CN')}>
        {new Date(at).toLocaleTimeString('zh-CN', { hour12: false })}
      </time>
    </div>
    <p>{r.message}</p>
    {r.totalBytes !== null && <>
      <div className="pc-line pc-total">
        <span>{r.status === 'partial' ? '已统计容量' : '目录容量'}</span>
        <b title={r.totalBytes.toLocaleString('zh-CN') + ' 字节'}>{bytes(r.totalBytes)}</b>
      </div>
      <div className="pc-meter" aria-hidden="true"><div style={{ width: r.databaseBytes / r.totalBytes * 100 + '%' }}/></div>
      <dl>
        <div><dt>数据库</dt><dd>{bytes(r.databaseBytes)}</dd></div>
        <div><dt>其他文件</dt><dd>{bytes(r.totalBytes - r.databaseBytes)}</dd></div>
        <div><dt>已统计文件</dt><dd>{r.fileCount.toLocaleString('zh-CN')} 个</dd></div>
        <div><dt>数据库版本</dt><dd>{String(r.schemaVersion).padStart(3, '0')}</dd></div>
      </dl>
      {r.status === 'partial' && <p className="pc-warning">已跳过 {r.skippedCount.toLocaleString('zh-CN')} 项。
        {r.truncated && '扫描达到上限，部分文件未计入。'}</p>}
    </>}
  </section>
}
