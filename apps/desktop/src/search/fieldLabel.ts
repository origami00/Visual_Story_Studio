const fields: Record<string, string> = {
  timeModel: '时间模型标识', timeModelLabel: '时间模型', category: '类别',
  'scene/number': '场号', 'scene/setting': '内外景', 'scene/location': '剧本地点',
  'speech/characterNameSnapshot': '台本名', 'speech/delivery': '说话方式',
  'speech/parenthetical': '表演提示', 'speech/dialogueType': '对白类型',
  'scene/goal': '场景目标', 'scene/conflict': '场景冲突', 'scene/outcome': '场景结果',
  'scene/time': '场景时间', 'scene/place': '场景地点',
  text: '正文', title: '名称', description: '说明', summary: '摘要',
  workDisplayName: '作品内人物名', workRole: '作品角色说明', quote: '摘录',
  body: '标记内容', functions: '叙事功能',
}

export function fieldLabel(field: string) {
  const tag = /^functions\/(\d+)$/.exec(field)
  if (tag) return '叙事功能 · 第 ' + (Number(tag[1]) + 1) + ' 项'
  if (Object.hasOwn(fields, field)) return fields[field]
  if (field.startsWith('aliases/')) return '人物别名'
  if (field.startsWith('profile/')) return '人物档案'
  if (field.startsWith('scene/clues/')) return '场景线索'
  if (field.startsWith('attributes/')) return '自定义属性'
  return field
}
