import { describe, expect, it } from 'vitest'
import type { UpgradeInfo, UpgradeResult } from './native'
import { matchesUpgradePlan, matchesUpgradeReceipt, parseUpgradeRequirement } from './upgradeGuard'

const projectId = '11111111-2222-4333-8444-000000000001'
const otherId = '11111111-2222-4333-8444-000000000002'
const path = 'C:\\Synthetic\\Story'
const marker = `VSS_UPGRADE_REQUIRED:${projectId}:`
const plan: UpgradeInfo = {
  projectId, path, token: '11111111-2222-4333-8444-000000000007', from: 27, to: 28, bytes: 8192, title: '合成作品',
}
const receipt: UpgradeResult = {
  project: { id: projectId, path, title: plan.title, works: [] },
  from: 27, to: 28, backupPath: 'Synthetic/pre-migration/database.sqlite',
}

describe('desktop upgrade handshake', () => {
  it.each([4, 5, 6, 27])('recognizes the native schema %s in string and Error forms', from => {
    expect(parseUpgradeRequirement(marker + from)).toEqual({ projectId, from })
    expect(parseUpgradeRequirement(Error(marker + from))).toEqual({ projectId, from })
  })

  it.each(['', '3', '04', ' 4', '4\n', '+4', '4.0', '0x4', '4e0', '9007199254740992', '4:5'])(
    'refuses a noncanonical or unsupported source schema %j', version => {
      expect(parseUpgradeRequirement(marker + version)).toBeUndefined()
    },
  )

  it('refuses another message code or a noncanonical project ID', () => {
    expect(parseUpgradeRequirement('UNEXPECTED:' + projectId + ':4')).toBeUndefined()
    expect(parseUpgradeRequirement(`VSS_UPGRADE_REQUIRED:${projectId.replace('-4333-', '-7333-')}:4`)).toBeUndefined()
    expect(parseUpgradeRequirement(`VSS_UPGRADE_REQUIRED:${projectId.replace('-8444-', '-aBcd-')}:4`)).toBeUndefined()
    expect(parseUpgradeRequirement({ message: marker + 4 })).toBeUndefined()
  })

  it('requires the right project, source, advancing native target and live token', () => {
    expect(matchesUpgradePlan({ projectId, from: 27 }, plan)).toBe(true)
    expect(matchesUpgradePlan({ projectId, from: 29 }, { ...plan, from: 29 })).toBe(false)
    for (const change of [{ projectId: otherId }, { from: 26 }, { to: 27 }, { to: 28.1 }, { token: 'unknown' }]) {
      expect(matchesUpgradePlan({ projectId, from: 27 }, { ...plan, ...change })).toBe(false)
    }
  })

  it('ties upgrade consent to the selected list entry while preserving the native picker', () => {
    const required = { projectId, from: 27 }
    const selected = { id: projectId, path, title: plan.title }
    expect(matchesUpgradePlan(required, plan, selected)).toBe(true)
    for (const change of [{ id: otherId }, { title: '旧标题' }, { path: 'D:\\Other' }])
      expect(matchesUpgradePlan(required, plan, { ...selected, ...change })).toBe(false)
    expect(matchesUpgradePlan(required, { ...plan, title: '更名后的项目' })).toBe(true)
  })

  it('does not bind an editor on a receipt for another project, path or migration', () => {
    expect(matchesUpgradeReceipt(plan, receipt)).toBe(true)
    expect(matchesUpgradeReceipt(plan, { ...receipt, from: 26 })).toBe(false)
    expect(matchesUpgradeReceipt(plan, { ...receipt, to: 29 })).toBe(false)
    expect(matchesUpgradeReceipt(plan, { ...receipt, backupPath: '' })).toBe(false)
    expect(matchesUpgradeReceipt(plan, { ...receipt, project: { ...receipt.project, id: otherId } })).toBe(false)
    expect(matchesUpgradeReceipt(plan, { ...receipt, project: { ...receipt.project, title: '另一登记标题' } })).toBe(false)
    expect(matchesUpgradeReceipt(plan, { ...receipt, project: { ...receipt.project, path: 'D:\\Other' } })).toBe(false)
  })
})
