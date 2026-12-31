import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { pendingAttachmentFromDataUrl, pendingImageFromDataUrl } from '../chat/attachments';
import { readFileAsDataUrl } from '../avatars/upload';
import { DraftStore } from '../chat/drafts';
import type { SendTracker } from '../chat/sendTracker';
import { shouldSendOnEnter } from '../chat/send';
import { ChatDraftInput } from '../components/ChatDraftInput';
import { VideoPicker, VideoPlayer } from '../components/Video';
import type { CoreClient, ExternalParticipant, GroupMemberSummary, GroupSummary } from '../protocol';
import { validateSpeaker, type GroupTimelineItem } from './model';
import { VideoDraftCapabilities } from './VideoDraftCapabilities';
import { pendingPath, reconcileSent, useVideoDraft } from './videoDraft';
import type { GroupComposerDraft } from './GroupView';

const emptyGroupDraft: GroupComposerDraft = { text: '', speaker: '' };

export interface GroupComposerBarProps {
  client: CoreClient;
  group: GroupSummary;
  activeMembers: GroupMemberSummary[];
  solo: GroupMemberSummary | undefined;
  owner: GroupMemberSummary | ExternalParticipant | undefined;
  externalOwner: ExternalParticipant | undefined;
  templates: string[];
  timeline: GroupTimelineItem[];
  groupDraftStore: DraftStore<GroupComposerDraft>;
  sendTracker?: SendTracker;
  sendBlocked: boolean;
  sendProgress?: React.ReactNode;
  busy: boolean;
  setBusy: (value: boolean) => void;
  onSendingChange: (sending: boolean) => void;
  ownerSetDisabled: boolean;
  autoReplyMeaning: string;
  roundCapNotice: string | null;
  onBeforeSend: () => void;
  onReload: () => Promise<boolean> | void;
  onError: (message: string) => void;
  remote?: boolean;
  phone: boolean;
  tab: 'chat' | 'members';
  membersOpen: boolean;
  editor: 'member' | 'announcement' | 'settings' | 'retention' | null;
  draftInputRef: React.RefObject<HTMLTextAreaElement | null>;
  attachVideoRef: React.MutableRefObject<(id: string) => void>;
  initialExpanded: boolean;
  onToggleExpand: (expanded: boolean) => void;
}

export function GroupComposerBar({
  client,
  group,
  activeMembers,
  solo,
  owner,
  externalOwner,
  templates,
  timeline,
  groupDraftStore,
  sendTracker,
  sendBlocked,
  sendProgress,
  busy,
  setBusy,
  onSendingChange,
  ownerSetDisabled,
  autoReplyMeaning,
  roundCapNotice,
  onBeforeSend,
  onReload,
  onError,
  remote,
  phone,
  tab,
  membersOpen,
  editor,
  draftInputRef,
  attachVideoRef,
  initialExpanded,
  onToggleExpand,
}: GroupComposerBarProps) {
  const [composerExpanded, setComposerExpanded] = useState(initialExpanded);
  const [speakerError, setSpeakerError] = useState<string | null>(null);
  const [sending, setSendingState] = useState(false);
  const [mentionDismissed, setMentionDismissed] = useState(false);
  const sendingRef = useRef<symbol | null>(null);
  const pendingMention = useRef<GroupComposerDraft | null>(null);

  const directExternal = group.directExternal === true;
  const directParticipant =
    group.directParticipant ??
    group.externalParticipants?.find((participant) => participant.sourceKind === 'independent') ??
    null;
  const directRevoked = directExternal && (!directParticipant || directParticipant.revokedAt !== null);

  const setSending = (value: boolean) => {
    setSendingState(value);
    onSendingChange(value);
  };

  const drafts = useSyncExternalStore(groupDraftStore.subscribe, groupDraftStore.getSnapshot);
  const { text: draft, speaker, pinned, images = [], videos = [] } = drafts.get(group.id) ?? emptyGroupDraft;
  const activeSpeaker = activeMembers.some((member) => member.id === speaker) ? speaker : '';

  const mentionCandidates = directExternal
    ? []
    : [
        ...activeMembers.map((member) => ({
          id: member.id,
          name: member.name,
          external: false,
          online: false,
        })),
        ...(group.externalParticipants ?? [])
          .filter(
            (participant) =>
              participant.sourceKind === 'independent' && participant.revokedAt === null && participant.read,
          )
          .map((participant) => ({
            id: participant.id,
            name: participant.name,
            external: true,
            online: participant.online === true,
          })),
      ];
  const mentionMatch = !directExternal && !mentionDismissed ? /(?:^|\s)@([^\s@]*)$/.exec(draft) : null;
  const mentionQuery = mentionMatch ? mentionMatch[1].toLowerCase() : null;
  const visibleMentionCandidates =
    mentionQuery === null
      ? []
      : mentionCandidates.filter((candidate) => candidate.name.toLowerCase().includes(mentionQuery));
  const insertMention = (name: string) => {
    const next = draft.replace(/(^|\s)@([^\s@]*)$/, `$1@${name} `);
    setDraft(next);
    setMentionDismissed(false);
    setSpeakerError(null);
    draftInputRef.current?.focus();
  };

  const setDraft = (text: string) =>
    groupDraftStore.update(group.id, (current) => ({
      ...(current ?? emptyGroupDraft),
      text,
      plainVideoText: undefined,
      pendingVideoPath: remote ? undefined : pendingPath(text, current?.pendingVideoPath)?.path,
      ...(current === pendingMention.current && { speaker: '' }),
    }));

  const setSpeaker = (value: string) =>
    groupDraftStore.update(group.id, (current) => ({
      ...(current ?? emptyGroupDraft),
      speaker: value,
      pinned: false,
    }));

  const videoDraft = useVideoDraft(
    client,
    groupDraftStore,
    group.id,
    group.workspace,
    !!remote,
    drafts.get(group.id),
    sending,
  );
  attachVideoRef.current = videoDraft.attach;

  useLayoutEffect(() => {
    if (sending || remote || !drafts.get(group.id)?.videos?.length) return;
    const ids = new Set(timeline.flatMap((item) => (item.role === 'user' ? item.videoIds ?? [] : [])));
    const currentDraft = drafts.get(group.id)!;
    if (currentDraft.videos!.some((id) => ids.has(id))) {
      groupDraftStore.update(group.id, (current) =>
        current ? reconcileSent(current, ids) : { text: '', speaker: '' },
      );
    }
  }, [sending, remote, group.id, drafts, timeline, groupDraftStore]);

  const capabilityKey = JSON.stringify([group.id, solo?.id, solo?.template, solo?.configRevision, sendBlocked]);
  const [imageTarget, setImageTarget] = useState<string>();
  const [switchFailure, setSwitchFailure] = useState('');

  useLayoutEffect(() => {
    setSending(false);
    setSwitchFailure('');
    sendingRef.current = null;
    return () => {
      sendingRef.current = null;
    };
  }, [capabilityKey]);

  useEffect(() => {
    setImageTarget(undefined);
    if (!solo || sendBlocked || !sendTracker) return;
    let live = true;
    void client
      .request<{ imagesSupported: boolean }>('session.imageCapability', { sessionId: group.id })
      .then((result) => {
        if (live && result?.imagesSupported) setImageTarget(capabilityKey);
      })
      .catch(() => {
        /* Recheck on reconnect or explicit send of a retained attachment. */
      });
    return () => {
      live = false;
    };
  }, [client, capabilityKey, sendTracker, group.id, solo?.id]);

  const changeSoloTemplate = async (templateName: string) => {
    if (!solo || busy || sendBlocked) return;
    setSwitchFailure('');
    setBusy(true);
    try {
      await client.request('session.switchTemplate', {
        sessionId: group.id,
        expectedMemberId: solo.id,
        templateName,
        expectedRevision: solo.configRevision,
      });
      await onReload();
    } catch (error) {
      setSwitchFailure('切换模板「' + templateName + '」失败，已保留原配置和草稿。' + String(error));
    } finally {
      setBusy(false);
    }
  };

  const attach = async (files: File[]) => {
    try {
      const added = await Promise.all(
        files.map(async (file) =>
          directExternal
            ? pendingAttachmentFromDataUrl(file.name, await readFileAsDataUrl(file))
            : pendingImageFromDataUrl(file.name, await readFileAsDataUrl(file)),
        ),
      );
      groupDraftStore.update(group.id, (current) => ({
        ...(current ?? emptyGroupDraft),
        images: [...(current?.images ?? []), ...added],
      }));
    } catch (error) {
      onError((directExternal ? '读取附件失败。' : '读取图片失败。') + String(error));
    }
  };

  const send = async () => {
    if (sendingRef.current || sendBlocked || videoDraft.busy) return;
    const snapshot = draft;
    const original = drafts.get(group.id);
    if (directExternal) {
      if (directRevoked) {
        setSpeakerError('该外部调用者已被撤销，直聊房当前仅可只读查看。');
        return;
      }
      const directError = validateSpeaker({
        speaker: null,
        text: snapshot || (images.length ? '[附件]' : ''),
        viewMessages: [],
        directExternal: true,
      });
      if (directError) {
        setSpeakerError(directError.message);
        return;
      }
      setSpeakerError(null);
      const token = Symbol();
      sendingRef.current = token;
      const unlock = () => {
        if (sendingRef.current !== token) return;
        sendingRef.current = null;
        setSending(false);
      };
      const consumeDraft = () =>
        groupDraftStore.update(group.id, (current) =>
          current === original ? { text: '', speaker: '' } : current ?? emptyGroupDraft,
        );
      setSending(true);
      onBeforeSend();
      try {
        const params: Record<string, unknown> = {
          groupId: group.id,
          text: snapshot,
        };
        if (sendTracker) {
          const submission = sendTracker.submit(
            'group.send',
            group.id,
            params,
            images.length
              ? images.map((item) => ({ filename: item.name, base64: item.base64, allowAnyFile: true }))
              : undefined,
          );
          consumeDraft();
          queueMicrotask(unlock);
          await submission;
        } else {
          if (images.length) {
            const uploaded: string[] = [];
            for (const item of images) {
              const { path } = await client.request<{ path: string }>('attachment.upload', {
                filename: item.name,
                base64: item.base64,
                allowAnyFile: true,
              });
              uploaded.push(path);
            }
            params.attachments = uploaded;
          }
          await client.request('group.send', params);
          consumeDraft();
        }
        await onReload();
      } catch (sendError) {
        if (sendingRef.current === token || !images.length) {
          onError(`发送失败：${sendError instanceof Error ? sendError.message : String(sendError)}`);
        }
      } finally {
        unlock();
      }
      return;
    }
    if (speaker && !activeSpeaker) {
      setSpeakerError('点名的成员已离群，请取消点名或重新选择。');
      return;
    }
    if (images.length && (!solo || !sendTracker)) {
      setSpeakerError('此会话暂不能发送图片。请移除附件，或保留草稿。');
      return;
    }
    const error = validateSpeaker({
      speaker: activeSpeaker || null,
      text: snapshot || (videos.length ? '[视频]' : images.length ? '[图片]' : ''),
      viewMessages: [],
      reactionsEnabled: activeMembers.length === 1 || (!externalOwner && group.reactionsEnabled),
    });
    if (error && (error.code === 'no_speaker' || error.code === 'no_trigger')) {
      setSpeakerError(error.message);
      return;
    }
    setSpeakerError(null);
    if (activeMembers.length === 0) {
      onError('群里还没有成员：先添加第一位成员再发送');
      return;
    }
    if (!owner) {
      onError('请先在群设置中指定群主');
      return;
    }
    const token = Symbol();
    sendingRef.current = token;
    const unlock = () => {
      if (sendingRef.current !== token) return;
      sendingRef.current = null;
      setSending(false);
    };
    const consumeDraft = () =>
      groupDraftStore.update(group.id, (current) =>
        current === original ? { text: '', speaker: pinned ? speaker : '', pinned } : current ?? emptyGroupDraft,
      );
    setSending(true);
    onBeforeSend();
    try {
      const params: Record<string, unknown> = {
        groupId: group.id,
        text: snapshot,
      };
      if (videos.length) params.videoIds = videos;
      if (activeSpeaker && !solo) params.speaker = activeSpeaker;
      if (images.length) {
        const capability = await client.request<{ imagesSupported: boolean }>('session.imageCapability', {
          sessionId: group.id,
        });
        if (sendingRef.current !== token || groupDraftStore.getSnapshot().get(group.id) !== original) return;
        if (!capability.imagesSupported) {
          setImageTarget(undefined);
          throw new Error('当前模板不支持图片，已保留草稿和附件。');
        }
        params.expectImagesSupported = true;
      }
      if (sendTracker) {
        const submission = sendTracker.submit(
          'group.send',
          group.id,
          params,
          images.length ? images.map((image) => ({ filename: image.name, base64: image.base64 })) : undefined,
        );
        const waiting = params.speaker && !pinned ? { text: '', speaker } : null;
        if (waiting) {
          pendingMention.current = waiting;
          groupDraftStore.update(group.id, (current) =>
            current === original ? waiting : current ?? emptyGroupDraft,
          );
        } else consumeDraft();
        queueMicrotask(unlock);
        let accepted = false;
        try {
          accepted = await submission;
        } finally {
          if (waiting && pendingMention.current === waiting) pendingMention.current = null;
          if (waiting && accepted && groupDraftStore.getSnapshot().get(group.id) === waiting) {
            groupDraftStore.update(group.id, () => emptyGroupDraft);
          }
        }
      } else {
        await client.request('group.send', params);
        consumeDraft();
      }
      await onReload();
    } catch (sendError) {
      if (sendingRef.current === token || !images.length) {
        onError(`发送失败：${sendError instanceof Error ? sendError.message : String(sendError)}`);
      }
    } finally {
      unlock();
    }
  };

  useEffect(() => {
    if (import.meta.env.MODE !== 'paired-acceptance' || editor || tab !== 'chat') return;
    return client.onPairedAction?.((action, id) => {
      if (id !== group.id || images.length || videos.length || speaker) return;
      const check = '手机端续签核对。请简短确认收到，无需操作文件。';
      if (action === 'prepareMessage' && !draft) setDraft(check);
      if (action === 'sendMessage' && draft === check) void send();
    });
  });

  return (
    <div
      className="group-composer border-t border-line px-4 py-2"
      data-workspace-editor={tab === 'chat' && !(phone && membersOpen) ? 'groupComposer' : undefined}
      data-workspace-id={group.id}
      data-dirty={!!draft || !!speaker || !!images.length || !!videos.length}
      data-attachments={images.length + videos.length}
      data-pending={sending || videoDraft.busy}
      data-sending={sending}
      data-draft-version={remote ? undefined : videoDraft.version}
      data-videos={videos.join(',')}
      data-importing={videoDraft.busy && !videoDraft.error}
    >
      {videoDraft.busy && (
        <div role="status" className="flex gap-3 text-sm">
          {videoDraft.error ?? '正在导入媒体…'}
          <button type="button" onClick={videoDraft.cancel}>
            {!draft ? '取消' : images.length || videos.length ? '保留已有附件，新路径作为文字' : '仅发文字'}
          </button>
        </div>
      )}
      {roundCapNotice !== null && (
        <p className="mb-1 text-xs text-warn" data-testid="round-cap-notice">
          {roundCapNotice}
        </p>
      )}
      {speakerError && (
        <p role="alert" className="mb-1 text-xs text-warn">
          {speakerError}
        </p>
      )}
      {switchFailure && (
        <p role="alert" data-testid="switch-failure" className="text-xs text-danger">
          {switchFailure}
        </p>
      )}
      {videos.length > 0 && (
        <VideoDraftCapabilities client={client} groupId={group.id} members={activeMembers} videoIds={videos} />
      )}
      {videos.length > 0 && (
        <div className="flex gap-2 overflow-x-auto">
          {videos.map((id) => (
            <div key={id} className="shrink-0">
              <VideoPlayer client={client} id={id} remove={() => videoDraft.detach(id, 'remove')} />
              {drafts.get(group.id)?.clips?.[id]?.original && (
                <button
                  type="button"
                  className="block text-xs text-accent"
                  disabled={videoDraft.busy || sending}
                  onClick={() => videoDraft.detach(id, 'textOnly')}
                >
                  仅发路径
                </button>
              )}
            </div>
          ))}
        </div>
      )}
      {images.length > 0 && (
        <div className="mb-1 flex flex-wrap items-center gap-2 text-xs">
          {images.map((image, index) => {
            const showPreview = image.isImage !== false && image.dataUrl.startsWith('data:image/');
            return (
              <button
                type="button"
                key={image.id + index}
                aria-label={(showPreview ? '移除图片 ' : '移除附件 ') + image.name}
                className="flex items-center gap-1 rounded-card border border-line bg-surface px-2 py-1"
                onClick={() =>
                  groupDraftStore.update(group.id, (current) => ({
                    ...(current ?? emptyGroupDraft),
                    images: current?.images?.filter((item) => item !== image),
                  }))
                }
              >
                {showPreview ? (
                  <img src={image.dataUrl} className="h-8 w-8 object-cover" alt={image.name} />
                ) : (
                  <span data-testid="pending-file-chip" className="max-w-40 truncate text-fg">
                    📎 {image.name}
                  </span>
                )}{' '}
                ×
              </button>
            );
          })}
        </div>
      )}
      {visibleMentionCandidates.length > 0 && (
        <div
          role="listbox"
          aria-label="提及成员或外部参与者"
          data-testid="mention-popover"
          className="mb-1 flex flex-wrap gap-1 rounded-card border border-line bg-surface p-1 text-xs shadow-e2"
        >
          {visibleMentionCandidates.map((candidate) => (
            <button
              key={candidate.id}
              type="button"
              role="option"
              data-testid={`mention-candidate-${candidate.id}`}
              data-external={candidate.external ? 'true' : undefined}
              onClick={() => insertMention(candidate.name)}
              className="inline-flex items-center gap-1 rounded-card border border-line px-2 py-1 text-fg hover:border-accent hover:bg-surface-2"
            >
              <span>@{candidate.name}</span>
              {candidate.external && (
                <span className="inline-flex items-center gap-1 text-muted">
                  <span
                    aria-hidden="true"
                    className={`inline-block h-1.5 w-1.5 rounded-full ${candidate.online ? 'bg-ok' : 'bg-muted'}`}
                  />
                  外部
                </span>
              )}
            </button>
          ))}
        </div>
      )}
      <div className="group-composer-row">
        <div className="group-composer-actions flex min-w-0 flex-wrap items-center gap-2">
          {!directExternal && (
            <VideoPicker
              client={client}
              groupId={group.id}
              disabled={busy || sending || (videoDraft.busy && !videoDraft.error)}
              onError={onError}
              choose={videoDraft.choose}
            />
          )}
          {directExternal && (
            <label
              data-testid="direct-attach-file"
              className="inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center rounded-card border border-line px-2 text-xs text-muted hover:text-fg"
              title="添加图片或文件"
            >
              <span aria-hidden="true">＋ 附件</span>
              <input
                aria-label="添加图片或文件"
                className="sr-only"
                type="file"
                multiple
                disabled={busy || sending || sendBlocked || directRevoked}
                onChange={(event) => {
                  void attach(Array.from(event.target.files ?? []));
                  event.target.value = '';
                }}
              />
            </label>
          )}
          {!directExternal && imageTarget === capabilityKey && (
            <label
              className="inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center text-muted"
              title="添加图片"
            >
              <span aria-hidden="true">＋</span>
              <input
                aria-label="添加图片"
                className="sr-only"
                type="file"
                accept="image/*"
                multiple
                disabled={busy || sending}
                onChange={(event) => {
                  void attach(Array.from(event.target.files ?? []));
                  event.target.value = '';
                }}
              />
            </label>
          )}
          {directExternal ? null : solo ? (
            <label className="group-speaker relative flex items-center gap-1 text-xs text-muted" title={solo.template}>
              <span className="max-w-32 truncate">
                {solo.name === solo.template ? solo.name : `${solo.name} · ${solo.template}`}
              </span>
              {templates.length > 0 && (
                <select
                  aria-label={solo.name + ' 切换模板'}
                  data-testid="composer-template-select"
                  value={solo.template}
                  className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
                  disabled={sendBlocked || busy || sending || group.busy || ownerSetDisabled}
                  onChange={(event) => void changeSoloTemplate(event.target.value)}
                >
                  {!templates.includes(solo.template) && (
                    <option disabled value={solo.template}>
                      {solo.template}（不在列表）
                    </option>
                  )}
                  {templates.map((name) => (
                    <option key={name} value={name}>
                      {name}
                    </option>
                  ))}
                </select>
              )}
            </label>
          ) : (
            <label className="group-speaker flex items-center gap-1 text-xs text-muted">
              @
              <select
                aria-label="请谁回复"
                data-testid="speaker-select"
                value={activeSpeaker}
                title={autoReplyMeaning}
                disabled={!activeMembers.length}
                onChange={(event) => {
                  setSpeaker(event.target.value);
                  setSpeakerError(null);
                }}
                className="h-7 min-w-0 rounded-card border border-line bg-surface px-1 text-xs"
              >
                <option value="" title={autoReplyMeaning}>
                  {externalOwner || !group.reactionsEnabled ? '请选择成员' : '自动选择'}
                </option>
                {activeMembers.map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {speaker && (
            <>
              {!solo && activeSpeaker && (
                <button
                  type="button"
                  className="text-xs text-muted"
                  aria-pressed={!!pinned}
                  onClick={() =>
                    groupDraftStore.update(group.id, (current) => ({
                      ...(current ?? emptyGroupDraft),
                      pinned: !pinned,
                    }))
                  }
                >
                  {pinned ? '已固定' : '固定'}
                </button>
              )}
              <button
                type="button"
                aria-label="取消点名"
                onClick={() => {
                  setSpeaker('');
                  setSpeakerError(null);
                }}
              >
                ×
              </button>
            </>
          )}
        </div>
        {(composerExpanded || draft.length > 120 || draft.split('\n').length > 3) && (
          <button
            type="button"
            data-testid="group-expand-composer"
            aria-controls="group-draft"
            onPointerDown={(event) => {
              if (event.button === 0 && document.activeElement === draftInputRef.current) event.preventDefault();
            }}
            aria-expanded={composerExpanded}
            onClick={() => {
              const expanded = !composerExpanded;
              setComposerExpanded(expanded);
              onToggleExpand(expanded);
            }}
            className="group-expand-composer rounded-card border border-line px-2 text-xs text-muted"
          >
            {composerExpanded ? '收起输入' : '展开输入'}
          </button>
        )}
        <ChatDraftInput
          inputRef={draftInputRef}
          id="group-draft"
          expanded={composerExpanded}
          data-testid="group-input"
          data-workspace-field="message"
          value={draft}
          disabled={directExternal ? directRevoked : activeMembers.length === 0}
          onChange={(event) => {
            setDraft(event.target.value);
            setMentionDismissed(false);
            if (!directExternal) videoDraft.input(event.target.value, event.nativeEvent);
            setSpeakerError(null);
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && visibleMentionCandidates.length > 0) {
              event.preventDefault();
              setMentionDismissed(true);
              return;
            }
            if (
              !phone &&
              shouldSendOnEnter({
                key: event.key,
                shiftKey: event.shiftKey,
                keyCode: event.keyCode,
                nativeEvent: event.nativeEvent,
              })
            ) {
              event.preventDefault();
              void send();
            }
          }}
          placeholder={
            directExternal
              ? directRevoked
                ? '该外部调用者已被撤销，当前只读'
                : directParticipant
                  ? `发消息给 ${directParticipant.name}`
                  : '输入消息'
              : activeMembers.length === 0
                ? '先添加第一位成员'
                : '输入消息'
          }
          className="group-draft min-w-0 resize-none rounded-card border border-line bg-surface px-2 py-1 text-sm"
        />
        <button
          type="button"
          data-testid="group-send"
          disabled={
            directExternal
              ? busy || sending || sendBlocked || directRevoked
              : busy || sending || sendBlocked || videoDraft.busy || !owner
          }
          onClick={() => void send()}
          className="group-send rounded-card bg-accent px-3 py-2 text-sm font-semibold text-bg disabled:opacity-40"
        >
          {sending && !sendTracker ? '发送中…' : '发送'}
        </button>
      </div>
      {sendProgress}
    </div>
  );
}
