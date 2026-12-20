export type VideoRecipientMode = 'native' | 'frames' | 'analysis' | 'unavailable' | 'unknown';
export type VideoRecipient = { name: string; mode: VideoRecipientMode };

const modeText: Record<VideoRecipientMode, string> = {
  native: '原片可尝试交给模型，声音未必能识别',
  frames: '抽帧只看画面，听不到音轨',
  analysis: '已设置另一个分析服务，可能向它发送画面',
  unavailable: '无法查看画面，可改选支持视频或图片的成员',
  unknown: '能力未知',
};

const audioText = (hasAudio: boolean | null) =>
  hasAudio === true ? '文件含音轨' : hasAudio === false ? '文件无音轨' : '音轨未知';

const readableName = (name: string) => (typeof name === 'string' ? name.trim() : '') || '未知成员';

export function VideoRecipients({ recipients, hasAudio }: {
  recipients: readonly VideoRecipient[];
  hasAudio: boolean | null;
}) {
  if (!recipients.length) return null;
  const groups: { mode: VideoRecipientMode; names: string[] }[] = [];
  for (const recipient of recipients) {
    const mode: VideoRecipientMode = Object.hasOwn(modeText, recipient.mode) ? recipient.mode : 'unknown';
    let group = groups.find(item => item.mode === mode);
    if (!group) {
      group = { mode, names: [] };
      groups.push(group);
    }
    const name = readableName(recipient.name);
    if (!group.names.includes(name)) group.names.push(name);
  }
  const differ = groups.length > 1;
  return <section aria-label="视频接收说明" className="space-y-1 text-xs text-muted">
    <p>{audioText(hasAudio)}</p>
    <ul className="space-y-1">
      {groups.map(group => <li key={group.mode} className="break-words">
        <span>{modeText[group.mode]}</span>
        {differ && <>：<span className="text-fg">{group.names.join('、')}</span></>}
      </li>)}
    </ul>
  </section>;
}
