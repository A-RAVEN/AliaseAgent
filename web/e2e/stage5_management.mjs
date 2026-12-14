// The parent harness owns the sole running instance, the real CLI and the
// checkpoint file. Each key records a completed operation on this data root.
import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'

function fingerprint(value) {
  const ordered = v => Array.isArray(v) ? v.map(ordered)
    : v !== null && typeof v === 'object'
      ? Object.fromEntries(Object.keys(v).sort().map(k => [k, ordered(v[k])]))
      : v
  return createHash('sha256').update(JSON.stringify(ordered(value))).digest('hex')
}

export async function management(rpc, record) {
  const log = record.management ??= {}
  if (log.complete === true) return
  const tag = log.tag ??= 'mgmt-' + randomUUID().slice(0, 12)
  const initial = tag + '-initial'
  const derived = tag + '-derived'
  const step = async (key, fn) => {
    if (!Object.hasOwn(log, key)) {
      log.pending = key
      const result = await fn()
      log[key] = result ?? true
      delete log.pending
    }
    return log[key]
  }
  const rejected = (key, method, params) => step(key, async () => {
    await assert.rejects(() => rpc(method, params), e => e.code === -32602)
    return { method, code: -32602 }
  })
  const checkId = id => {
    assert.ok(typeof id === 'string' && id.length > 0, 'Missing resource identifier')
    return id
  }

  const baseline = await step('readConfiguration', async () => {
    const cfg = await rpc('config.get')
    for (const p of Object.values(cfg.providers)) {
      assert.equal('api_key' in p || 'apiKey' in p, false)
    }
    const general = cfg.agentTypes.general
    assert.ok(general.model && Object.hasOwn(cfg.providers, general.provider))
    assert.ok(cfg.tools.includes('read_file'))
    assert.equal(Object.hasOwn(cfg.agentTypes, initial), false)
    assert.equal(Object.hasOwn(cfg.agentTypes, derived), false)
    return { hash: fingerprint(cfg), model: general.model, provider: general.provider }
  })
  // The only proposed entry is synthetic, with no key and an invalid URL.
  await rejected('rejectMalformedConfiguration', 'config.save', {
    providers: { [tag]: { base_url: './invalid-provider' } }
  })
  await step('configurationUnchanged', async () => {
    assert.equal(fingerprint(await rpc('config.get')), baseline.hash)
  })

  const workspace = await step('discoverWorkspace', async () => {
    const dirs = await rpc('workspace.listDirs')
    const child = dirs.directories.find(item => item.name === 'workspace')
    assert.ok(child?.path, 'Expected an isolated workspace subdirectory under the test root')
    return { root: dirs.path, path: child.path }
  })

  const sceneId = await step('createScene', async () => {
    const { scene } = await rpc('scene.create', { name: tag })
    assert.equal(scene.name, tag)
    return checkId(scene.id)
  })
  await step('sceneListed', async () => {
    const { scenes } = await rpc('scene.list')
    assert.ok(scenes.some(s => s.id === sceneId && s.name === tag))
  })
  const promptId = await step('saveRole', async () => {
    const { item } = await rpc('prompt.save', {
      sceneId, name: tag + '-role', kind: 'role', summary: '合成测试资料',
      body: '固定修订一', tags: [tag], capabilities: ['write_file']
    })
    assert.equal(item.revision, 1)
    assert.equal(item.sceneId, sceneId)
    return checkId(item.id)
  })
  const role = { id: promptId, revision: 1 }
  const promptComposition = { sceneId, role }
  await step('searchRoleWithoutBody', async () => {
    const { items } = await rpc('prompt.search', { sceneId, query: tag, tags: [tag], kind: 'role' })
    assert.equal(items.length, 1)
    assert.equal(items[0].id, promptId)
    assert.equal('body' in items[0], false)
  })
  await step('previewMissingCapability', async () => {
    const preview = await rpc('prompt.preview', { promptComposition, tools: ['read_file'], privateNotes: '预览说明' })
    assert.equal(preview.rendered, '固定修订一\n\n预览说明')
    assert.deepEqual(preview.missingCapabilities, ['write_file'])
  })
  await step('createTemplate', async () => {
    const { created, template } = await rpc('template.save', {
      name: initial, provider: baseline.provider, model: baseline.model,
      systemPrompt: tag, maxContextTokens: 32000, tools: ['read_file'],
      inputModalities: ['text'], promptComposition
    })
    assert.equal(created, true)
    assert.equal(template.name, initial)
    return initial
  })
  await step('patchTemplate', async () => {
    const { template } = await rpc('template.patch', {
      name: initial, changes: { systemPrompt: tag + '\n第二行', compactionThresholdPercent: 37 }
    })
    assert.equal(template.system_prompt, tag + '\n第二行')
    assert.equal(template.compaction_threshold_percent, 37)
    assert.deepEqual(template.tools, ['read_file'])
  })
  await rejected('rejectUnknownField', 'template.patch', { name: initial, changes: { unknownAttribute: true } })
  await step('deriveTemplate', async () => {
    const { created, template } = await rpc('template.derive', {
      name: derived, source: initial, changes: { inputModalities: ['text', 'image'] }
    })
    assert.equal(created, true)
    assert.equal(template.name, derived)
    assert.equal(template.compaction_threshold_percent, 37)
    return derived
  })
  await step('templatesListed', async () => {
    const { templates, fields, tools } = await rpc('template.list')
    assert.ok(fields.systemPrompt && tools.includes('read_file'))
    const a = templates.find(t => t.name === initial)
    const b = templates.find(t => t.name === derived)
    assert.deepEqual(a.input_modalities, ['text'])
    assert.deepEqual(b.input_modalities, ['text', 'image'])
    assert.deepEqual(b.promptComposition, promptComposition)
    assert.equal(a.system_prompt, b.system_prompt)
  })

  const sessionId = await step('createSession', async () => {
    const { session } = await rpc('session.create', {
      title: tag, agentType: initial, workspace: workspace.root,
      promptComposition, privateNotes: '单聊说明'
    })
    assert.equal(session.agentType, initial)
    return checkId(session.id)
  })
  await step('renameSession', async () => {
    const { session } = await rpc('session.rename', { sessionId, title: tag + '-renamed' })
    assert.equal(session.title, tag + '-renamed')
  })
  await rejected('rejectRelativeWorkspace', 'session.setWorkspace', { sessionId, workspace: './relative' })
  await step('changeSessionWorkspace', async () => {
    const { session } = await rpc('session.setWorkspace', { sessionId, workspace: workspace.path })
    assert.equal(session.workspace, workspace.path)
  })
  await step('switchTemplateRetainsPrompt', async () => {
    const changed = await rpc('session.switchTemplate', { sessionId, templateName: derived })
    assert.equal(changed.templateName, derived)
    assert.equal(changed.promptSnapshotRetained, true)
  })
  await step('sessionImageCapability', async () => {
    const result = await rpc('session.imageCapability', { sessionId })
    assert.equal(result.templateName, derived)
    assert.equal(result.imagesSupported, true)
  })
  await rejected('rejectReferencedTemplateDeletion', 'template.delete', { templateName: derived })
  await rejected('rejectAmbiguousCursor', 'message.query', { sessionId, pageSize: 1, cursor: 2, before: 9 })
  await step('emptyMessagePage', async () => {
    const page = await rpc('message.query', { sessionId, pageSize: 5, compact: true })
    assert.deepEqual(page.messages, [])
    assert.equal(page.nextCursor, null)
    assert.equal(page.prevCursor, null)
  })

  const groupId = await step('createGroup', async () => {
    const { group } = await rpc('group.create', {
      title: tag + '-group', owner:{name:'初始群主',templateName:initial}, commonNotes: '小组共用说明', workspace: workspace.root,
      reactionsEnabled: false, parallelEnabled: false, maxRounds: 2
    })
    assert.equal(group.maxRounds, 2)
    return checkId(group.id)
  })
  await step('changeGroupWorkspace', async () => {
    const { group } = await rpc('group.setWorkspace', { groupId, workspace: workspace.path })
    assert.equal(group.workspace, workspace.path)
  })
  const member = await step('addGroupMember', async () => {
    const { member } = await rpc('group.member.add', {
      groupId, name: '成员甲', templateName: initial, overrides: { toolsSubset: [] },
      promptComposition, privateNotes: '成员甲专用说明'
    })
    assert.deepEqual(member.effective.tools, [])
    return { id: checkId(member.id), revision: checkId(member.configRevision) }
  })
  const memberId = member.id
  await rejected('rejectDuplicateMember', 'group.member.add', { groupId, name: '成员甲', templateName: initial })
  await step('updateGroupMember', async () => {
    const changed = await rpc('group.member.update', {
      groupId, memberId, expectedRevision: member.revision, name: '成员乙',
      templateName: derived, clearOverrides: true
    })
    assert.equal(changed.member.id, memberId)
    assert.equal(changed.member.name, '成员乙')
    assert.notEqual(changed.configRevision, member.revision)
    assert.equal(changed.promptSnapshotRetained, true)
    return checkId(changed.configRevision)
  })
  await rejected('rejectStaleMemberRevision', 'group.member.update', {
    groupId, memberId, expectedRevision: member.revision, name: '冲突修改'
  })
  await step('assignOwnerAndUpdateGroup', async () => {
    const { group } = await rpc('group.update', {
      groupId, ownerMemberId: memberId, maxRounds: 3,
      parallelEnabled: true, reactionsEnabled: true, commonNotes: '修改后的共用说明'
    })
    assert.equal(group.ownerMemberId, memberId)
    assert.equal(group.maxRounds, 3)
    assert.equal(group.parallelEnabled, true)
    assert.equal(group.reactionsEnabled, true)
  })
  await step('groupViewHasNoInventedContext', async () => {
    const view = await rpc('group.view', { groupId, memberId, compact: true })
    assert.equal(view.memberId, memberId)
    assert.equal(view.snapshot, null)
  })
  await step('sessionAndGroupLists', async () => {
    const { sessions } = await rpc('session.list')
    const session = sessions.find(s => s.id === sessionId)
    assert.equal(session.workspace, workspace.path)
    assert.equal(session.agentType, derived)
    assert.equal(session.title, tag + '-renamed')
    assert.ok(sessions.some(s => s.id === groupId && s.kind === 'group'))
    const { groups } = await rpc('group.list')
    const g = groups.find(g => g.id === groupId)
    assert.equal(g.commonNotes, '修改后的共用说明')
    assert.equal(g.workspace, workspace.path)
    assert.equal(g.ownerMemberId, memberId)
    assert.equal(g.busy, false)
    const m = g.members.find(m => m.id === memberId)
    assert.equal(m.name, '成员乙')
    assert.equal(m.template, derived)
    assert.deepEqual(m.effective.tools, ['read_file'])
  })

  await step('editPrompt', async () => {
    const { item } = await rpc('prompt.save', { sceneId, id: promptId, baseRevision: 1, body: '修订二' })
    assert.equal(item.revision, 2)
    return item.revision
  })
  await rejected('rejectStalePrompt', 'prompt.save', { sceneId, id: promptId, baseRevision: 1, body: '冲突文本' })
  await step('readOriginalPrompt', async () => {
    const { item } = await rpc('prompt.read', { sceneId, ...role })
    assert.equal(item.body, '固定修订一')
  })
  for (const [key, params, own, other] of [
    ['singlePromptIsFrozen', { sessionId }, '单聊说明', '成员甲专用说明'],
    ['memberPromptIsFrozen', { sessionId: groupId, memberId }, '成员甲专用说明', '单聊说明']
  ]) {
    await step(key, async () => {
      const { snapshot } = await rpc('prompt.snapshot', params)
      assert.ok(snapshot.rendered.includes('固定修订一') && snapshot.rendered.includes(own))
      assert.ok(!snapshot.rendered.includes('修订二') && !snapshot.rendered.includes(other))
      if (params.memberId) {
        assert.ok(snapshot.rendered.includes('小组共用说明'))
        assert.ok(!snapshot.rendered.includes('修改后的共用说明'))
      }
    })
  }
  await rejected('rejectRemoveOwner', 'group.member.remove', {groupId, memberId})
  const restoredOwner = (await rpc('group.list')).groups.find(g => g.id === groupId).members.find(m=>m.name==='初始群主').id
  await step('removeFormerOwner', async () => {
    await rpc('group.update', {groupId, ownerMemberId:restoredOwner})
    const removed = await rpc('group.member.remove', { groupId, memberId })
    assert.equal(removed.removed, true)
  })
  await step('ownerTransferredAndHistoryKept', async () => {
    const { groups } = await rpc('group.list')
    const g = groups.find(g => g.id === groupId)
    assert.equal(g.ownerMemberId, restoredOwner)
    assert.ok(g.members.find(m => m.id === memberId)?.removedAt > 0)
  })
  for (const [key, method, params] of [
    ['deleteGroup', 'group.delete', { groupId }],
    ['deleteSession', 'session.delete', { sessionId }],
    ['deleteDerivedTemplate', 'template.delete', { templateName: derived }],
    ['deleteInitialTemplate', 'template.delete', { templateName: initial }]
  ]) {
    await step(key, async () => {
      const result = await rpc(method, params)
      assert.equal(result.deleted, true)
    })
  }
  await step('archiveRole', async () => {
    const result = await rpc('prompt.archive', { sceneId, id: promptId, baseRevision: 2 })
    assert.equal(result.ok, true)
  })
  await step('resourcesRemoved', async () => {
    const { sessions } = await rpc('session.list')
    assert.equal(sessions.some(s => [sessionId, groupId].includes(s.id)), false)
    const { items } = await rpc('prompt.search', { sceneId })
    assert.equal(items.length, 0)
    assert.equal(fingerprint(await rpc('config.get')), baseline.hash)
  })
  log.complete = true
}
