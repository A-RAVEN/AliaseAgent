// 输入区（change `web-management-ui` 2.2；change `improve-chat-tool-experience` 4.1/4.2）。
//
// 职责：
//   - 图片粘贴 / 选择 → 预览 → 随 attachments 一起交给上层（上传与校验在核心）；
//   - **发送未被确认接收前不丢草稿与附件**：等待 `onSend` 的结果，成功才清本次快照；
//     用户在这期间继续输入 / 加图不会被清掉（跨会话的迟到回执也按提交快照丢弃）；
//   - 运行中提供停止入口，`stopping` 时显示「停止中…」并等真实终态（不提前假装空闲）；
//   - 发送失败显示原因与重试；模板缺当前工具时给出换模板 / 编辑模板入口；
//   - Enter 发送、Shift+Enter 换行、输入法组词确认不发送（与群输入同一判据）。
import { DraftStore } from '../chat/drafts';
import { ChatDraftInput } from './ChatDraftInput';
import { usePhonePages } from '../layout/phoneNavigation';
import { useEffect, useImperativeHandle, useMemo, useRef, useState, useSyncExternalStore, type ClipboardEvent, type ChangeEvent, type KeyboardEvent, type Ref } from 'react';

import { pendingImageFromDataUrl, type PendingImage } from '../chat/attachments';
import {
  missingTemplateTools,
  shouldSendOnEnter,
  type SendFailureInfo,
  type SendOutcome,
} from '../chat/send';
import { formatSwitchFailure, type AgentSwitchFailure } from '../manage/logic';
import { shouldRenderTemplateSelector, templateOptions } from '../manage/templateSelector';

export interface ComposerProps {
  imagesSupported?: boolean | null;
  onRefreshImageCapability?: () => void;
  imageDraftRef?: Ref<(name: string, url: string) => void>;
  disabled: boolean;
  sendDisabled?: boolean;
  templateSwitchDisabled?: boolean;
  draftStore?: DraftStore<Draft>;
  /**
   * 发送（App 注入）：只有核心确认接收用户消息后才算成功。
   *
   * 兼容既有注入式挂架：返回 `undefined` / `void` 视为立即成功（旧挂架没有收执）。
   */
  onSend: (text: string, images?: PendingImage[], expectImagesSupported?: boolean) => Promise<SendOutcome> | SendOutcome | void;
  /** 当前会话 id：切换会话时清空本地草稿，并丢弃旧会话的迟到回执。 */
  sessionId?: string | null;
  /** 是否有选中会话（空聊天屏不渲染模板下拉）。 */
  sessionSelected?: boolean;
  /** 可选模板名（核心 `template.list`）；空数组 = 不渲染模板下拉。 */
  templates?: string[];
  /** 当前会话的模板名（下拉的选中值）。 */
  currentAgentType?: string | null;
  /** 切换当前会话的模板（核心 `session.switchTemplate`）；不注入 = 不渲染下拉。 */
  onSwitchTemplate?: (templateName: string) => void;
  /** 最近一次切换失败（含阶段与候选名）；null = 没有失败。 */
  switchFailure?: AgentSwitchFailure | null;
  /** 当前模板声明的工具清单（`template.list` 的模板摘要）。 */
  templateTools?: string[];
  /** 当前已注册工具目录（`template.list` 的 tools）；空 = 还没加载，不据此误报。 */
  availableTools?: string[];
  /** 打开模板管理（App 注入）；不注入时不渲染「编辑模板」。 */
  onEditTemplate?: () => void;
  /** 正在运行（含已提交但核心还没回报终态）；true 时发送入口换成停止。 */
  running?: boolean;
  /** 已请求停止、尚未收到真实终态。 */
  stopping?: boolean;
  /** 停止失败的原因（可归因；按钮回到「重试停止」）。 */
  stopError?: string | null;
  /** 已取消并回到空闲：显示一次「已取消」终态。 */
  cancelled?: boolean;
  /** 请求停止（App 注入 `agent.cancel`）。 */
  onStop?: () => void;
  /** App 记录的最近一次发送失败（与本地 `onSend` 结果合并显示）。 */
  sendFailure?: SendFailureInfo | null;
}

/** 把一个 File 读成 data URL（浏览器 API；纯逻辑在 `chat/attachments.ts`）。 */
function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error(`读取文件失败：${file.name}`));
    reader.onload = () => resolve(String(reader.result ?? ''));
    reader.readAsDataURL(file);
  });
}

/** 模板警告：缺的工具（模板声明 − 当前目录）。 */
function templateWarningText(templateName: string, missing: string[]): string {
  return `当前模板「${templateName}」缺少当前环境不可用的工具：${missing.join('、')}。可先换模板，或去模板管理里修正后再发送。`;
}

/** 发送失败但已确认是模板工具问题：只保留这一份「模板 + 工具」清单。 */
function templateFailureText(templateName: string, missing: string[]): string {
  return `模板「${templateName}」缺少当前不可用的工具：${missing.join('、')}（核心判定为未知工具）。修好后点「重试」，只会再发送一次。`;
}

/** 一个会话的本地草稿（切走再回来仍可恢复）。 */
export interface Draft {
  input: string;
  images: PendingImage[];
  attachError: string | null;
}

const kEmptyDraft: Draft = { input: '', images: [], attachError: null };

export function Composer({
  imagesSupported,
  onRefreshImageCapability,
  imageDraftRef,
  disabled,
  sendDisabled = false,
  templateSwitchDisabled = false,
  draftStore,
  onSend,
  sessionId = null,
  sessionSelected = false,
  templates = [],
  currentAgentType = null,
  onSwitchTemplate,
  switchFailure = null,
  templateTools = [],
  availableTools = [],
  onEditTemplate,
  running = false,
  stopping = false,
  stopError = null,
  cancelled = false,
  onStop,
  sendFailure = null,
}: ComposerProps) {
  // 草稿按会话保存（change `improve-chat-tool-experience` 4.1）：切走再回来仍拿回
  // 未发送的原文 / 图片；迟到的失败回执也只补回**原会话**的提交快照，不碰新会话。
  const phone = usePhonePages()?.phone === true;
  const [expanded, setExpanded] = useState(false);
  const sessionKey = sessionId ?? '';
  const [localDraftStore] = useState(() => new DraftStore<Draft>());
  const store = draftStore ?? localDraftStore;
  const drafts = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const draft = drafts.get(sessionKey) ?? kEmptyDraft;
  const { input, images, attachError } = draft;
  const capabilityPending = images.length > 0 && imagesSupported === null;
  const needsTextConfirmation = images.length > 0 && imagesSupported === false;
  const [sendingSessions, setSendingSessions] = useState<string[]>([]);
  const sending = sendingSessions.includes(sessionKey);
  // 本地失败（`onSend` 返回失败时的即时展示）；App 注入的 `sendFailure` 优先。
  const [localFailures, setLocalFailures] = useState<Record<string, SendFailureInfo>>({});
  const localFailure = localFailures[sessionKey] ?? null;
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const templateSelectRef = useRef<HTMLSelectElement | null>(null);
  // 同步防重入：React 的 `sending` state 是异步的；按会话各记一份。
  const sendingRef = useRef<Set<string>>(new Set());

  const updateDraftFor = (
    key: string,
    update: (current: Draft) => Draft,
  ) => {
    store.update(key, (current) => update(current ?? kEmptyDraft));
  };
  const setInput = (value: string | ((current: string) => string)) => {
    updateDraftFor(sessionKey, (current) => ({
      ...current,
      input: typeof value === 'function' ? value(current.input) : value,
    }));
  };
  const setImages = (
    value: PendingImage[] | ((current: PendingImage[]) => PendingImage[]),
  ) => {
    updateDraftFor(sessionKey, (current) => ({
      ...current,
      images: typeof value === 'function' ? value(current.images) : value,
    }));
  };
  const setAttachError = (value: string | null) => {
    updateDraftFor(sessionKey, (current) => ({ ...current, attachError: value }));
  };
  useImperativeHandle(imageDraftRef, () => (name, url) => {
    const image = pendingImageFromDataUrl(name, url);
    setImages(previous => [...previous, image]);
  });

  const showTemplateSelector =
    onSwitchTemplate !== undefined && shouldRenderTemplateSelector(sessionSelected, templates);
  const canSwitchTemplate = !disabled && !templateSwitchDisabled;
  const missingTools = useMemo(
    () => missingTemplateTools(templateTools, availableTools),
    [templateTools, availableTools],
  );
  const failure = sendFailure ?? localFailure;
  // 模板预检与发送失败指向同一模板时，**只显示一份**「模板 + 缺失工具」清单：
  // 失败分支优先用核心回报的模板名，工具取两边的并集去重（通常完全相同）。
  const guidanceTools = [
    ...new Set([...(failure?.missingTools ?? []), ...missingTools]),
  ];
  const guidanceTemplate = failure?.templateName ?? currentAgentType ?? '（当前模板）';
  const failureHasToolDetails = failure !== null && failure.missingTools.length > 0;

  // 上层清掉失败（换模板 / 改模板 / 重新发送）时，本地的旧失败提示一起收掉。
  // 只在 `sendFailure` 真的从「有」变为「没有」时清：单纯切会话不应擦掉原会话
  // 自己记录的本地下发失败（否则切回来会看不到原因）。
  const previousSendFailureRef = useRef<SendFailureInfo | null>(null);
  useEffect(() => {
    const previous = previousSendFailureRef.current;
    previousSendFailureRef.current = sendFailure;
    if (previous === null || sendFailure !== null) return;
    // App 的失败已被清掉（换 / 改模板、重新发送）：本地的镜像提示全部收掉。
    // 单纯切会话（null → null）不会走到这里，原会话的本地失败仍可恢复。
    setLocalFailures({});
  }, [sendFailure, sessionKey]);

  const addFiles = async (files: File[]) => {
    if (files.length === 0) return;
    setAttachError(null);
    for (const file of files) {
      if (!file.type.startsWith('image/')) {
        setAttachError(`只支持图片附件：${file.name}（${file.type || '未知类型'}）`);
        continue;
      }
      try {
        const dataUrl = await readFileAsDataUrl(file);
        setImages((previous) => [...previous, pendingImageFromDataUrl(file.name, dataUrl)]);
      } catch (error: unknown) {
        setAttachError(error instanceof Error ? error.message : String(error));
      }
    }
  };

  const removeImage = (id: string) => {
    setImages((previous) => previous.filter((image) => image.id !== id));
  };

  /**
   * 发送本次输入快照。
   *
   * 不在点击时清空：`onSend` 成功（核心确认接收）才清掉**本次提交的那一份**；
   * 失败时保留原文与附件（用户已改写的部分继续保留，不被旧快照覆盖）。
   */
  const submit = async (confirmTextFallback = false) => {
    if (capabilityPending || (needsTextConfirmation && !confirmTextFallback)) return;
    if (disabled || sendDisabled || running || sendingRef.current.has(sessionKey)) return;
    const text = input.trim();
    const snapshotText = input;
    const snapshotImages = images;
    if (!text && snapshotImages.length === 0) return;
    const submitSession = sessionKey;
    sendingRef.current.add(submitSession);
    setSendingSessions((previous) =>
      previous.includes(submitSession) ? previous : [...previous, submitSession],
    );
    setLocalFailures((previous) => {
      if (!Object.prototype.hasOwnProperty.call(previous, submitSession)) return previous;
      const next = { ...previous };
      delete next[submitSession];
      return next;
    });
    try {
      const expected = snapshotImages.length > 0 ? imagesSupported : undefined;
      const submission = Promise.resolve(typeof expected === 'boolean'
        ? onSend(text, snapshotImages, expected)
        : onSend(text, snapshotImages));
      if (draftStore) updateDraftFor(submitSession, () => kEmptyDraft);
      const rawOutcome: unknown = await submission;
      const outcome =
        rawOutcome === undefined || rawOutcome === null
          ? undefined
          : (rawOutcome as SendOutcome);
      if (outcome === undefined || outcome.ok) {
        if (draftStore) return;
        const submittedIds = new Set(snapshotImages.map((image) => image.id));
        updateDraftFor(submitSession, (current) => ({
          ...current,
          input: current.input === snapshotText ? '' : current.input,
          images: current.images.filter((image) => !submittedIds.has(image.id)),
          attachError: current.input === snapshotText ? null : current.attachError,
        }));
        return;
      }
      setLocalFailures((previous) => ({ ...previous, [submitSession]: outcome.failure }));
      // 失败时恢复本次提交的草稿（只补回用户还没重新输入的那部分）。
      updateDraftFor(submitSession, (current) => {
        const existing = new Set(current.images.map((image) => image.id));
        const missing = snapshotImages.filter((image) => !existing.has(image.id));
        return {
          ...current,
          input: current.input.length === 0 ? snapshotText : current.input,
          images: missing.length === 0 ? current.images : [...missing, ...current.images],
        };
      });
    } catch (error: unknown) {
      if (draftStore) updateDraftFor(submitSession, (current) => {
        const existing = new Set(current.images.map((image) => image.id));
        return {
          ...current,
          input: current.input || snapshotText,
          images: [...snapshotImages.filter((image) => !existing.has(image.id)), ...current.images],
        };
      });
      const message = error instanceof Error ? error.message : String(error);
      setLocalFailures((previous) => ({
        ...previous,
        [submitSession]: {
          message,
          templateName: currentAgentType,
          missingTools: [],
        },
      }));
    } finally {
      sendingRef.current.delete(submitSession);
      setSendingSessions((previous) =>
        previous.includes(submitSession)
          ? previous.filter((entry) => entry !== submitSession)
          : previous,
      );
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (phone || expanded) return;
    if (
      shouldSendOnEnter({
        key: event.key,
        shiftKey: event.shiftKey,
        keyCode: event.keyCode,
        nativeEvent: event.nativeEvent,
      })
    ) {
      event.preventDefault();
      void submit();
    }
  };

  const onPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const files: File[] = [];
    for (const item of Array.from(event.clipboardData?.items ?? [])) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) files.push(file);
      }
    }
    if (files.length > 0) {
      event.preventDefault();
      void addFiles(files);
    }
  };

  const onPickFiles = (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.target.files ?? []);
    void addFiles(files);
    event.target.value = '';
  };

  const focusTemplateSelect = () => {
    const select = templateSelectRef.current;
    if (select === null) return;
    select.focus();
    const picker = select as HTMLSelectElement & { showPicker?: () => void };
    try {
      picker.showPicker?.();
    } catch {
      // 浏览器拒绝 showPicker（例如不是用户手势）不影响 focus 这一步。
    }
  };

  const stopLabel = stopping ? '停止中…' : stopError !== null ? '重试停止' : '停止';

  return (
    <footer data-testid="composer-footer" className="flex single-composer-footer shrink-0 flex-col border-t border-line px-3 py-2">
      <div className="single-composer-extras min-h-0 overflow-y-auto overscroll-contain">
      {images.length > 0 && (
        <div data-testid="pending-images" className="mb-2 flex gap-2 overflow-x-auto">
          {images.map((image) => (
            <div
              key={image.id}
              data-testid="pending-image"
              className="relative h-16 w-16 shrink-0 overflow-hidden rounded-card border border-line"
            >
              <img src={image.dataUrl} alt={image.name} className="h-full w-full object-cover" />
              <button
                type="button"
                data-testid="pending-image-remove"
                title={`移除 ${image.name}`}
                aria-label={`移除 ${image.name}`}
                onClick={() => removeImage(image.id)}
                className="absolute right-0 top-0 flex size-11 items-center justify-center rounded-card bg-bg/80 text-xs text-danger sm:size-5"
              >
                ×
              </button>
            </div>
          ))}
        </div>
      )}
      {(capabilityPending || needsTextConfirmation) && (
        <div data-testid="image-preflight" className="mb-2 flex flex-wrap items-center gap-x-2 text-xs text-warn">
          <p role="status">
            {capabilityPending
              ? '图片输入能力待确认。'
              : '当前模板只能接收文字。可换模板、移除图片，或用文字说明替代图片。'}
          </p>
          {capabilityPending && onRefreshImageCapability && (
            <button type="button" onClick={onRefreshImageCapability} disabled={disabled || templateSwitchDisabled}
              className="min-h-11 px-2 text-accent sm:min-h-7">
              重新查询
            </button>
          )}
          {needsTextConfirmation && !running && (
            <button type="button" data-testid="send-text-fallback" onClick={() => void submit(true)}
              disabled={disabled || sendDisabled || sending} className="min-h-11 px-2 text-accent disabled:opacity-40 sm:min-h-7">
              按文字发送
            </button>
          )}
        </div>
      )}
      {attachError && (
        <p
          data-testid="attach-error"
          className="mb-2 rounded-card border border-danger/40 bg-danger/10 px-2 py-1 text-xs text-danger"
        >
          {attachError}
        </p>
      )}
      {/* 切换失败提示（design D4）：留在输入区、保留 testid 与 formatSwitchFailure 文案。 */}
      {switchFailure && (
        <p
          data-testid="switch-failure"
          className="mb-2 rounded-card border border-danger/40 bg-danger/10 px-2 py-1 text-xs text-danger"
        >
          {formatSwitchFailure(switchFailure)}
        </p>
      )}
      {/* 模板预检与发送失败合并成同一份引导：模板名、缺失工具、换模板/编辑模板
          只出现一次；失败时在同一块里保留「重试」。 */}
      {failure !== null ? (
        <div
          data-testid="send-failure"
          role="alert"
          data-guidance-merged={guidanceTools.length > 0 ? 'true' : undefined}
          className="mb-2 rounded-card border border-danger/40 bg-danger/10 px-2 py-1 text-xs text-danger"
        >
          {guidanceTools.length > 0 ? (
            <>
              {!failureHasToolDetails && <p>{failure.message}</p>}
              <p
                data-testid="template-tool-warning"
                title={failureHasToolDetails ? failure.message : undefined}
                className={failureHasToolDetails ? '' : 'mt-1'}
              >
                {failureHasToolDetails
                  ? templateFailureText(guidanceTemplate, guidanceTools)
                  : templateWarningText(guidanceTemplate, guidanceTools)}
              </p>
            </>
          ) : (
            <>
              <p>{failure.message}</p>
              {failure.templateName !== null && (
                <p className="mt-1">模板：{failure.templateName}</p>
              )}
            </>
          )}
          <div className="mt-1 flex flex-wrap gap-2">
            <button
              type="button"
              data-testid="send-retry"
              disabled={sending || disabled || sendDisabled || running}
              onClick={() => void submit()}
              className="min-h-6 rounded-card border border-danger/40 px-2 py-1 text-danger disabled:opacity-40"
            >
              重试
            </button>
            {guidanceTools.length > 0 && showTemplateSelector && (
              <button
                type="button"
                data-testid="send-failure-switch-template"
                disabled={!canSwitchTemplate}
                onClick={focusTemplateSelect}
                className="min-h-6 rounded-card border border-danger/40 px-2 py-1 text-danger"
              >
                换模板
              </button>
            )}
            {guidanceTools.length > 0 && onEditTemplate !== undefined && (
              <button
                type="button"
                data-testid="send-failure-edit-template"
                onClick={onEditTemplate}
                className="min-h-6 rounded-card border border-danger/40 px-2 py-1 text-danger"
              >
                编辑模板
              </button>
            )}
          </div>
        </div>
      ) : sessionSelected && missingTools.length > 0 ? (
        <div
          data-testid="template-tool-warning"
          className="mb-2 rounded-card border border-warn/40 bg-warn/10 px-2 py-1 text-xs text-warn"
        >
          <p>{templateWarningText(currentAgentType ?? '（当前模板）', missingTools)}</p>
          <div className="mt-1 flex flex-wrap gap-2">
            {showTemplateSelector && (
              <button
                type="button"
                data-testid="template-switch-focus"
                disabled={!canSwitchTemplate}
                onClick={focusTemplateSelect}
                className="min-h-6 rounded-card border border-warn/40 px-2 py-1 text-warn"
              >
                换模板
              </button>
            )}
            {onEditTemplate !== undefined && (
              <button
                type="button"
                data-testid="template-edit-entry"
                onClick={onEditTemplate}
                className="min-h-6 rounded-card border border-warn/40 px-2 py-1 text-warn"
              >
                编辑模板
              </button>
            )}
          </div>
        </div>
      ) : null}
      {stopError !== null && (
        <p
          data-testid="stop-error"
          className="mb-2 rounded-card border border-danger/40 bg-danger/10 px-2 py-1 text-xs text-danger"
        >
          停止失败：{stopError}
        </p>
      )}
      {cancelled && !running && (
        <p
          data-testid="cancelled-notice"
          role="status"
          className="mb-2 rounded-card border border-line bg-surface px-2 py-1 text-xs text-muted"
        >
          已停止本轮，可继续发送。
        </p>
      )}
      </div>
      <div className="single-composer-row flex min-h-0 flex-wrap items-center gap-x-2 gap-y-1">
        <ChatDraftInput
          data-testid="composer"
          aria-label="输入消息"
          value={input}
          disabled={disabled}
          onChange={(event) => setInput(event.target.value)}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          placeholder={phone ? '输入消息（可粘贴图片）' : '输入一句话（可粘贴图片），Enter 发送（Shift+Enter 换行）'}
          expanded={expanded && !phone}
          className="min-h-11 single-composer-draft min-w-0 basis-full resize-none overflow-y-auto overscroll-contain rounded-card border border-line bg-surface px-3 py-1 text-base text-fg outline-none placeholder:text-muted focus:border-accent"
        />
        {showTemplateSelector && (
          <label className="flex min-w-0 single-template-label items-center gap-1 text-xs whitespace-nowrap text-muted">
            模板
            <select
              ref={templateSelectRef}
              data-testid="composer-template-select"
              value={currentAgentType ?? ''}
              disabled={!canSwitchTemplate}
              onChange={(event) => {
                if (canSwitchTemplate) onSwitchTemplate?.(event.target.value);
              }}
              className="h-11 min-w-11 rounded-card border border-line bg-surface px-1 text-xs sm:h-7"
            >
              {templateOptions(templates, currentAgentType).map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
        )}
        <button
          type="button"
          data-testid="image-button"
          title="选择图片"
          aria-label="选择图片"
          disabled={disabled}
          onClick={() => fileInputRef.current?.click()}
          className="min-h-11 min-w-11 shrink-0 rounded-card border border-line px-2 text-xs text-muted hover:text-fg disabled:opacity-40 sm:min-h-7"
        >
          图片
        </button>
        {!phone && (
          <button type="button" aria-expanded={expanded} onClick={() => setExpanded((previous) => !previous)}
            className="min-h-7 rounded-card border border-line px-2 text-xs text-muted hover:text-fg">
            {expanded ? '收起编辑器' : '展开编辑器'}
          </button>
        )}
        <input
          ref={fileInputRef}
          data-testid="image-input"
          type="file"
          accept="image/*"
          multiple
          onChange={onPickFiles}
          className="hidden"
        />
        {running ? (
          <button
            type="button"
            data-testid="composer-stop"
            disabled={stopping || disabled || onStop === undefined}
            onClick={(event) => {
              // The second click of a double-click on Send can land on Stop.
              if (event.detail <= 1) onStop?.();
            }}
            title={stopError ?? '请求停止本轮；真实终态到达前保持停止中'}
            className="ml-auto min-h-11 shrink-0 rounded-card border border-danger/40 px-3 text-sm font-semibold text-danger disabled:opacity-40 sm:min-h-8"
          >
            {stopLabel}
          </button>
        ) : (
          <button
            type="button"
            data-testid="send"
            onClick={() => void submit()}
            disabled={disabled || sendDisabled || sending || capabilityPending || needsTextConfirmation || (input.trim().length === 0 && images.length === 0)}
            className="ml-auto min-h-11 shrink-0 rounded-card bg-accent px-3 text-sm font-semibold text-bg disabled:opacity-40 sm:min-h-8"
          >
            {sending && !draftStore ? '发送中…' : '发送'}
          </button>
        )}
      </div>
    </footer>
  );
}
