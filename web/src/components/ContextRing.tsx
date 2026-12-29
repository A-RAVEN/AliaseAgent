// 上下文占用环（change `web-management-ui` 任务 2.3 / design D13；
// change `chat-bubbles-avatars` 任务 5.4 / design D6 增**紧凑环**）。
//
// 两种形态共用同一套 `ringSegments` 口径（`web/src/chat/ring.ts`，纯函数 + vitest）：
// 三段顺序固定 二级摘要 → 一级摘要 → 原文；整圈钳制；tokens 保留原值；固定开销不在环上。
//
//   - **完整环**（默认 120）：`arcPath` 实心扇形 + 旁置「对话 / 窗口 tokens」与三瓣图例
//     —— 保持现状外观，`data-testid="context-ring"`；
//   - **紧凑环**（成员卡片，32）：donut 描边环（同心 `<circle>` + `stroke-dasharray`），
//     只画环、不常驻数字，悬停 / 键盘聚焦弹 tokens 详情；`data-testid="member-ring-<id>"`，
//     **MUST NOT 输出 `context-ring`**（既有 8.6 用「没有快照 ⇒ context-ring 为 null」判据）。
import { useState } from 'react';

import type { ContextBreakdown, UsageDetail } from '../protocol';
import { avatarSizes } from '../tokens';
import { arcPath, kFullTurn, ringSegments } from '../chat/ring';
import type { MemberSnapshotState } from '../group/model';
import {
  memberRingState,
  RING_BASE_SIZE,
  RING_PADDING,
  ringGeometry,
} from '../group/cards';

/** 完整环的容器边长（= 基准尺寸；既有调用零改动）。 */
const RING_SIZE = RING_BASE_SIZE;
const RING_CENTER = RING_SIZE / 2;
/** 完整环是实心扇形，没有描边：半径 = 容器/2 − 留白 = 50（100/120 = 83.3%）。 */
const RING_RADIUS = RING_BASE_SIZE / 2 - RING_PADDING;

/** 三瓣的颜色/标签（顺序与 ringSegments 一致）。实心扇形用 `fill-*`。 */
const SLICE_CLASSES = ['fill-accent', 'fill-ok', 'fill-muted'] as const;
const LEGEND_CLASSES = ['text-accent', 'text-ok', 'text-muted'] as const;
/** 紧凑环是描边环，用 `stroke-*`（同一组颜色令牌，不新增颜色）。 */
const STROKE_CLASSES = ['stroke-accent', 'stroke-ok', 'stroke-muted'] as const;
const SEGMENT_LABELS = ['二级摘要', '一级摘要', '原文'] as const;

const reasons: Record<string, string> = {
  unverified_split: '缓存口径未验证', pending: '等待回报', cancelled: '已取消', interrupted: '请求中断', failed: '请求失败',
  overflow: '超出窗口', incomplete_usage: '字段不完整', invalid_counter: '计数无效',
  counter_conflict: '计数冲突', upload_unconfirmed: '未确认上传',
  cache_breakdown_conflict: '缓存明细不符', counter_overflow: '计数超出范围', empty_input: '没有有效输入',
};

export function UsageDetails({ detail }: { detail: UsageDetail }) {
  const actual = detail.actualInputTokens;
  const source =
    detail.source === 'messages.split.v1' || detail.source === 'messages.exclusive_proven.v1'
      ? '含缓存分项'
      : '含缓存总量';
  const reason = detail.reason ? (reasons[detail.reason] ?? '缺少完整用量') : '旧版快照';
  const hitRatio = detail.cacheMetrics?.cacheHitRatio;
  const anomaly = detail.cacheAnomaly;
  return (
    <dl className="mt-2 grid grid-cols-context-stats gap-x-3 gap-y-1 border-t border-line pt-2 text-xs text-muted tabular-nums">
      <dt>本地合计</dt><dd>{detail.usedTokens}（估算）</dd>
      <dt>校准调整</dt><dd>{detail.calibrationTokens ?? '未知'}
        {detail.calibrationSource && (detail.calibrationSource === 'messages.tool.v1' ? '（工具续轮）' : '（本地估算）')}
      </dd>
      <dt>发送前预算</dt><dd>{detail.estimatedInputTokens ?? '未知'}</dd>
      <dt>输出预留</dt><dd>{detail.reservedOutputTokens ?? '未知'}</dd>
      <dt>网关输入</dt><dd className="text-fg">{actual == null ? `未知（${reason}）` : `${actual}（${source}）`}</dd>
      {typeof hitRatio === 'number' && (
        <>
          <dt>缓存命中</dt>
          <dd data-testid="usage-cache-hit">
            {(hitRatio * 100).toFixed(1)}%（读 {detail.cacheMetrics?.cacheReadInputTokens ?? 0} / 未命中 {detail.cacheMetrics?.uncachedInputTokens ?? 0}）
          </dd>
        </>
      )}
      {anomaly && (
        <>
          <dt>缓存异常</dt>
          <dd data-testid="usage-cache-anomaly" className="text-warn">
            {anomaly.stopped
              ? '已触发缓存未命中保护暂停'
              : anomaly.kind === 'unexpected_prefix_mutation'
                ? '检测到意外前缀变化'
                : `连续低命中（${anomaly.consecutiveLowHit ?? 0} 次）`}
          </dd>
        </>
      )}
    </dl>
  );
}

export interface ContextRingProps {
  breakdown: ContextBreakdown;
  /** 容器边长；省略 = 既有 120 完整环（外观不变）。其它尺寸画 donut。 */
  size?: number;
}

/** donut 描边环（紧凑形态）：先画常驻轨道，再叠三瓣。 */
function DonutRing({
  breakdown,
  size,
}: {
  breakdown: ContextBreakdown;
  size: number;
}) {
  const geometry = ringGeometry(size);
  const segments = ringSegments(breakdown);
  const circumference = 2 * Math.PI * geometry.radius;
  const center = size / 2;
  let offset = 0;
  const slices = segments.map((segment, index) => {
    const dash = (segment.sweepRadians / kFullTurn) * circumference;
    const slice = { index, dash, offset, tokens: segment.tokens };
    offset += dash;
    return slice;
  });
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      aria-hidden="true"
      className="block"
    >
      {/* 常驻铺底轨道：三段全 0 时只剩它（不是空白盒）。 */}
      <circle
        cx={center}
        cy={center}
        r={geometry.radius}
        fill="none"
        strokeWidth={geometry.strokeWidth}
        className="stroke-line"
      />
      {slices.map((slice) =>
        slice.dash > 0 ? (
          <circle
            key={slice.index}
            data-testid="ring-slice"
            data-tokens={slice.tokens}
            data-sweep={segments[slice.index].sweepRadians}
            cx={center}
            cy={center}
            r={geometry.radius}
            fill="none"
            strokeWidth={geometry.strokeWidth}
            strokeDasharray={`${slice.dash} ${Math.max(0, circumference - slice.dash)}`}
            strokeDashoffset={-slice.offset}
            transform={`rotate(-90 ${center} ${center})`}
            className={STROKE_CLASSES[slice.index]}
          />
        ) : null,
      )}
    </svg>
  );
}

export function ContextRing({ breakdown, size = RING_SIZE }: ContextRingProps) {
  if (size !== RING_SIZE) {
    return <DonutRing breakdown={breakdown} size={size} />;
  }
  const segments = ringSegments(breakdown);
  if (segments.length === 0) {
    return (
      <p data-testid="ring-unavailable" className="text-xs text-muted">
        窗口未知，占用环不渲染。
      </p>
    );
  }
  let start = 0;
  const slices = segments.map((segment, index) => {
    const d = arcPath({
      center: RING_CENTER,
      radius: RING_RADIUS,
      startAngle: start,
      sweep: segment.sweepRadians,
    });
    start += segment.sweepRadians;
    return { index, d, ...segment };
  });

  return (
    <div className="flex flex-wrap items-center gap-3">
      <svg
        data-testid="context-ring"
        width={RING_SIZE}
        height={RING_SIZE}
        viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`}
        role="img"
        aria-label="上下文占用环"
      >
        {slices.map((slice) =>
          slice.d.length > 0 ? (
            <path
              key={slice.index}
              data-testid="ring-slice"
              data-tokens={slice.tokens}
              data-sweep={slice.sweepRadians}
              d={slice.d}
              className={SLICE_CLASSES[slice.index]}
            />
          ) : null,
        )}
      </svg>
      <div className="text-xs text-muted">
        <p data-testid="ring-total">
          对话估算 {breakdown.conversationTokens} / 窗口 {breakdown.windowTokens} tokens
        </p>
        <ul className="mt-1 space-y-1">
          {segments.map((segment, index) => (
            <li key={index} data-testid="ring-legend" data-tokens={segment.tokens}>
              <span className={LEGEND_CLASSES[index]}>■</span> {SEGMENT_LABELS[index]}（估算）{' '}
              {segment.tokens}
            </li>
          ))}
          <li data-testid="ring-fixed-overhead" className="text-muted">
            系统+工具（估算，环外） {breakdown.fixedOverheadTokens}
          </li>
        </ul>
        <UsageDetails detail={breakdown} />
      </div>
    </div>
  );
}

/**
 * 成员卡片上的紧凑环（change `chat-bubbles-avatars` D5 / D6）。
 *
 * 只画环、不常驻数字；悬停或键盘聚焦给 tokens 详情（**不要求百分比** —— web 的两只环
 * 都不在百分比条款内）。`loading` / `empty` / `error` 只给占位并标出状态，
 * MUST NOT 画一个空环冒充零占用。
 */
export function MemberRing({
  memberId,
  snapshot,
}: {
  memberId: string;
  snapshot: MemberSnapshotState | undefined;
}) {
  const [open, setOpen] = useState(false);
  const state = memberRingState(snapshot);
  const detailId = `member-ring-detail-${memberId}`;
  const testId = `member-ring-${memberId}`;
  const breakdown =
    snapshot !== undefined && snapshot.status === 'ok' ? snapshot.snapshot.breakdown : null;

  const label = state.kind === 'loading' ? '读取中' : state.kind === 'error' ? '读取失败' : '没有快照';
  const size = avatarSizes.member;
  const available = state.kind === 'ok' && breakdown !== null;
  const accessible = available
    ? `上下文占用：对话估算 ${breakdown.conversationTokens} / 窗口 ${breakdown.windowTokens} tokens`
    : `上下文占用：${label}`;
  return (
    <div className="relative flex shrink-0 items-center justify-center" style={{width:size, height:size}}>
      <div
        data-testid={testId}
        data-ring-state={state.kind}
        role="img"
        tabIndex={available ? 0 : -1}
        title={available ? undefined : accessible}
        aria-label={accessible}
        aria-describedby={open && available ? detailId : undefined}
        onMouseEnter={() => setOpen(true)}
        onMouseLeave={() => setOpen(false)}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        onKeyDown={(event) => {
          if (event.key === 'Escape') setOpen(false);
        }}
        className={'flex h-full w-full items-center justify-center rounded-full outline-none ' +
          (available ? '' : 'border border-line text-xs text-muted')}
      >
        {available ? <DonutRing breakdown={breakdown} size={size} /> : (state.kind === 'loading' ? '…' : '—')}
      </div>
      {open && available && (
        <div
          id={detailId}
          data-testid={detailId}
          role="tooltip"
          className="absolute left-0 top-full z-30 mt-1 w-60 rounded-card border border-line bg-surface p-2 text-xs text-muted shadow-e2"
        >
          <p data-testid={`${detailId}-total`}>
            对话估算 {breakdown.conversationTokens} / 窗口 {breakdown.windowTokens} tokens
          </p>
          <ul className="mt-1 space-y-1">
            {ringSegments(breakdown).map((segment, index) => (
              <li key={index} data-testid={`${detailId}-segment`} data-tokens={segment.tokens}>
                {SEGMENT_LABELS[index]}（估算） {segment.tokens}
              </li>
            ))}
            <li data-testid={`${detailId}-overhead`}>
              系统+工具（估算，环外） {breakdown.fixedOverheadTokens}
            </li>
          </ul>
          <UsageDetails detail={breakdown} />
        </div>
      )}
    </div>
  );
}
