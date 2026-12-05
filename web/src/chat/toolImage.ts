// 工具结果图片的**受控读取**（change `improve-chat-tool-experience` 3.3 / design D4）。
//
// 页面只拿得到工具活动的身份（sessionId + toolCallId + 可选 memberId），拿不到任意
// 文件路径；核心按这条身份在**该会话已保存的工具活动**里找 `image.path` 再读文件。
// 这里只负责参数形状、data URL 的 MIME 白名单与可归因错误文本。
import type { ToolCardModel } from './model';

export interface ToolImageParams {
  sessionId: string;
  toolCallId: string;
  /** 群成员私有工具活动：核心会核对消息 author，防止取到别的成员。 */
  memberId?: string;
}

export interface ToolImageResult {
  base64?: string;
  mediaType?: string;
  bytes?: number;
  width?: number;
  height?: number;
}

/** 允许内联到 `<img>` 的 MIME（不放 SVG：SVG 可携带脚本）。 */
const kAllowedImageMediaTypes = new Set([
  'image/png',
  'image/jpeg',
  'image/gif',
  'image/webp',
]);

/**
 * 图片 RPC 的归属参数；`null` = 这张卡没有可受控读取的图片。
 *
 * 只读工具活动自身的 `sessionId` / `imagePath`：绝不把 `imagePath` 当请求参数。
 */
export function toolImageParams(tool: ToolCardModel): ToolImageParams | null {
  const sessionId = tool.sessionId ?? '';
  if (sessionId.length === 0) return null;
  if (typeof tool.imagePath !== 'string' || tool.imagePath.length === 0) return null;
  const params: ToolImageParams = { sessionId, toolCallId: tool.id };
  if (typeof tool.memberId === 'string' && tool.memberId.length > 0) {
    params.memberId = tool.memberId;
  }
  return params;
}

/** `{mediaType, base64}` → data URL；缺内容 / 非白名单 MIME 时 null。 */
export function toolImageDataUrl(
  result: ToolImageResult | null | undefined,
): string | null {
  if (result === null || result === undefined || typeof result !== 'object') return null;
  const base64 = result.base64 ?? '';
  if (base64.length === 0) return null;
  const mediaType = (result.mediaType ?? '').toLowerCase();
  if (!kAllowedImageMediaTypes.has(mediaType)) return null;
  return `data:${mediaType};base64,${base64}`;
}

export function toolImageErrorMessage(error: unknown): string {
  if (error instanceof Error && error.message.length > 0) return error.message;
  if (typeof error === 'string' && error.length > 0) return error;
  return '图片读取失败（没有错误文本）';
}

/** 成功载荷缺内容 / MIME 不可内联时的可归因说明；正常返回 null。 */
export function toolImageResultError(
  result: ToolImageResult | null | undefined,
): string | null {
  if (result === null || result === undefined || typeof result !== 'object') {
    return '图片响应不是对象';
  }
  if (toolImageDataUrl(result) === null) {
    const base64 = result.base64 ?? '';
    if (base64.length === 0) return '图片响应没有可显示的内容';
    const mediaType = result.mediaType ?? '';
    return mediaType.length > 0
      ? `图片内容不可内联（${mediaType} 不在 PNG/JPEG/GIF/WebP 白名单里）`
      : '图片响应没有可显示的内容';
  }
  return null;
}
