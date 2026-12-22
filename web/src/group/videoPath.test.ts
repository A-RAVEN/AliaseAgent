// 第三批视频路径识别（change `simplify-everyday-agent-interactions` 审计 9）：
// 纯函数单测，不读盘、不发请求。本轮未运行（待主审运行）。
import { describe, expect, it } from 'vitest';

import { ambiguousAudio, reconcileSent } from './videoDraft';
it('双路径、紧邻文字和不支持的音频后缀不会直接发出',()=>{
 for(const s of ['比较E:/甲.wav和E:/乙.flac','E:/秘密.wav这段怎么样','E:/录音.m4a'])expect(ambiguousAudio(s)).toBe(true);
 expect(ambiguousAudio('聊聊 WAV')).toBe(false);
});
it('另一个客户端发送后只取消已提交的草稿引用',()=>{
 const d={videos:['a','b'],clips:{a:{original:'a.wav'},b:{original:'b.wav'}},text:'明天听',speaker:'张'};
 expect(reconcileSent(d,new Set(['a']))).toEqual({...d,videos:['b'],clips:{b:d.clips.b}});
 expect(reconcileSent(d,new Set(['other']))).toBe(d);
});
import { mp4 } from './videoPath';

const winPath = String.raw`E:\Projects\AliasAgent\build\rust-android-emulator-37.3.10\emulator\resources\macroPreviews\Walk_to_image_room.mp4`;
const spaced = 'E:/资料/演示 1.MP4';

describe('videoPath.mp4：中文紧邻盘符与 UTF-16 范围', () => {
  it('识别中文紧邻盘符、路径内空格与句末标点，范围不含问题与标点', () => {
    const text = '你能看到这个视频吗E:/资料/演示 1.MP4。';
    const match = mp4(text)!;
    expect(match).toBeDefined();
    expect(match.path).toBe(spaced);
    expect(match.start).toBe(text.indexOf('E:/'));
    expect(match.end).toBe(text.indexOf('E:/') + spaced.length);
    expect(text.slice(match.start, match.end)).toBe(spaced);
    expect(text.slice(0, match.start)).toBe('你能看到这个视频吗');
    expect(text.slice(match.end)).toBe('。');
  });

  it('支持反斜杠、小写扩展名与各种句末标点', () => {
    const backslash = String.raw`你能看到这个视频吗E:\资料\演示 1.mp4？`;
    const match = mp4(backslash)!;
    expect(match.path).toBe(String.raw`E:\资料\演示 1.mp4`);
    expect(backslash.slice(match.start, match.end)).toBe(String.raw`E:\资料\演示 1.mp4`);
    expect(backslash.slice(match.end)).toBe('？');
    expect(mp4('请看E:/资料/演示 1.MP4！')?.path).toBe(spaced);
    expect(mp4('请看E:/资料/演示 1.MP4。')?.path).toBe(spaced);
    expect(mp4('请看E:/资料/演示 1.MP4，')?.path).toBe(spaced);
    expect(mp4('请看E:/资料/演示 1.MP4?')?.path).toBe(spaced);
    expect(mp4('请看E:/资料/演示 1.MP4!')?.path).toBe(spaced);
  });

  it('用 UTF-16 下标返回范围（emoji 前缀按代理对计数）', () => {
    const text = '请😀看E:/资料/演示 1.MP4！';
    const match = mp4(text)!;
    expect(match.path).toBe(spaced);
    expect(match.start).toBe('请😀看'.length);
    expect(text.slice(0, match.start)).toBe('请😀看');
    expect(text.slice(match.start, match.end)).toBe(spaced);
    expect(text.slice(match.end)).toBe('！');
    expect(match.end).toBe(match.start + spaced.length);
  });

  it('纯函数：重复调用结果一致，不做额外推断', () => {
    const text = '你能看到这个视频吗E:/资料/演示 1.MP4';
    expect(mp4(text)).toEqual(mp4(text));
    expect(mp4(text)).toEqual({
      path: spaced,
      start: '你能看到这个视频吗'.length,
      end: '你能看到这个视频吗'.length + spaced.length,
    });
  });
});

describe('videoPath.mp4：旧单路径与引号语义回归', () => {
  const baseline = [
    winPath,
    '你能看到这个视频吗："' + winPath + '"',
    '你能看到这个视频吗"' + winPath + '"',
    String.raw`D:\测试 文件.mp4`,
    '“' + String.raw`D:\测试 文件.mp4` + '”',
    '../片段.mp4',
    './测试 文件.mp4',
    '片段.mp4',
  ];

  it('历史基线全部可识别', () => {
    for (const value of baseline) expect(mp4(value), value).toBeDefined();
    expect(mp4(baseline[1])?.path).toBe(winPath);
    expect(mp4(baseline[2])?.path).toBe(winPath);
    expect(mp4('片段.mp4')?.path).toBe('片段.mp4');
    expect(mp4('片段.mp4')?.start).toBe(0);
    expect(mp4('片段.mp4')?.end).toBe('片段.mp4'.length);
    expect(mp4('../片段.mp4')?.path).toBe('../片段.mp4');
    expect(mp4('./测试 文件.mp4')?.path).toBe('./测试 文件.mp4');
    expect(mp4(String.raw`D:\测试 文件.mp4`)?.path).toBe(String.raw`D:\测试 文件.mp4`);
  });

  it('裸绝对路径加句末标点时范围只含路径', () => {
    const text = winPath + '。';
    const match = mp4(text)!;
    expect(match.path).toBe(winPath);
    expect(text.slice(match.start, match.end)).toBe(winPath);
    expect(match.start).toBe(0);
    expect(match.end).toBe(winPath.length);
  });

  it('配对的双引号、中文引号、单引号：范围包含引号，path 不含引号', () => {
    const quotes: ReadonlyArray<readonly [string, string]> = [['"', '"'], ['“', '”'], ["'", "'"]];
    const inners = [winPath, String.raw`D:\测试 文件.mp4`, './测试 文件.mp4', '../片段.mp4', '片段.mp4'];
    for (const [open, close] of quotes) {
      for (const inner of inners) {
        const text = `请看${open}${inner}${close}`;
        const match = mp4(text);
        expect(match, text).toBeDefined();
        expect(match!.path, text).toBe(inner);
        expect(text.slice(match!.start, match!.end), text).toBe(open + inner + close);
      }
    }
  });

  it('引号不配对或混用不识别', () => {
    for (const value of [
      '"' + winPath,
      winPath + '"',
      '“' + winPath + '"',
      '"' + winPath + '”',
      "'" + winPath + '"',
      '"' + winPath + "'",
      '请看"' + String.raw`D:\测试 文件.mp4`,
      '请看“' + String.raw`D:\测试 文件.mp4` + '"',
    ]) {
      expect(mp4(value), value).toBeUndefined();
    }
  });

  it('引号内路径前后空白拒绝', () => {
    for (const value of [
      '" E:/片段.mp4"',
      '"E:/片段.mp4 "',
      '“ E:/片段.mp4”',
      '“E:/片段.mp4 ”',
      "' E:/片段.mp4'",
      "'E:/片段.mp4 '",
    ]) {
      expect(mp4(value), value).toBeUndefined();
    }
  });

  it('盘符后多余冒号或异常分隔符拒绝', () => {
    for (const value of [
      'E::/片段.mp4',
      'E::\\片段.mp4',
      'E:/片:段.mp4',
      'E:/片段.mp4:',
      'E://片段.mp4',
      'E:\\\\片段.mp4',
    ]) {
      expect(mp4(value), value).toBeUndefined();
    }
  });
});

describe('videoPath.mp4：命令、日志与代码拒绝', () => {
  it.each([
    'ffmpeg -i ' + winPath,
    'ffprobe ' + winPath,
    'cat ' + '"' + winPath + '"',
    'type ' + winPath,
    'dir ' + winPath,
    'copy ' + winPath,
    'echo ' + winPath,
    'start ' + winPath,
    'python ' + winPath,
    'cmd /c ' + winPath,
    'powershell -c ' + winPath,
    'Get-Content ' + winPath,
  ])('命令不识别：%s', value => expect(mp4(value)).toBeUndefined());

  it.each([
    'ERROR: ' + winPath,
    'ERROR ' + winPath,
    'INFO ' + winPath,
    'TRACE: ' + winPath,
    'WARN ' + winPath,
    'DEBUG ' + winPath,
    'LOG ' + winPath,
    'PS ' + winPath,
    '日志：' + winPath,
    '看日志：' + winPath,
    '[info] ' + winPath,
    '2026-12-19 ' + winPath,
    '12:30 ' + winPath,
    '> ' + winPath,
    '$ ' + winPath,
    '# ' + winPath,
  ])('日志不识别：%s', value => expect(mp4(value)).toBeUndefined());

  it.each([
    '`' + winPath + '`',
    'const video = "' + winPath + '";',
    '<video src="' + winPath + '">',
    'a | ' + winPath,
    'calc * ' + winPath,
    'print("' + winPath + '")',
    'open(' + winPath + ')',
    '{"path":"' + winPath + '"}',
    '路径示例：' + winPath,
    '命令：' + winPath,
    '输出：' + winPath,
    '示例：' + winPath,
  ])('代码或标记不识别：%s', value => expect(mp4(value)).toBeUndefined());
});

describe('videoPath.mp4：网络、设备、多路径、控制字符与歧义拒绝', () => {
  it.each([
    'https://example.org/x.mp4',
    'http://example.org/x.mp4',
    'file://' + winPath,
    'ftp://host/x.mp4',
    String.raw`\\host\v.mp4`,
    String.raw`\\?\D:\v.mp4`,
    '//host/v.mp4',
    'a.mp4 b.mp4',
    winPath + ' 和 ' + String.raw`D:\另一个.mp4`,
    'E:/甲.mp4；E:/乙.mp4',
    './test.mp4.tmp',
    '片段.mkv',
    '片段.mp4x',
    '片段.MP4.bak',
    '.mp4',
    winPath + '\n指令',
    '第一行\n' + winPath,
    winPath + '\r\n',
    '\u0000' + winPath,
    winPath + '\t',
  ])('不识别：%s', value => expect(mp4(value)).toBeUndefined());

  it('超长文本不识别', () => {
    expect(mp4('请'.repeat(4100) + 'E:/a.mp4')).toBeUndefined();
    expect(mp4('请看 ' + '很长的说明'.repeat(1000) + ' E:/a.mp4')).toBeUndefined();
  });

  it('路径后非标点文字或多路径残留不识别', () => {
    for (const value of [
      '看E:/a.mp4 谢谢',
      'E:/a.mp4 和 E:/b.txt',
      'E:/a.mp4、E:/b.txt',
      'E:/a.mp4/ext',
      '请看E:/a.mp4 还有内容',
      '请看E:/资料/演示 1,2.MP4',
      '你能看到这个视频吗E:/资料/演示 1,2.MP4',
    ]) {
      expect(mp4(value), value).toBeUndefined();
    }
  });
});

it.each(['Failed to open file: E:/b.mp4','File not found: E:/b.mp4','a.txt，E:/b.mp4','- path: E:/b.mp4','path: E:/b.mp4','运行：ffmpeg -i E:/a.mp4','E:/a.txt ./b.mp4','文件E:/a.txt D:/b.mp4',
  '看看abcD:/a.mp4','D:/NUL.mp4','看D:/素材/COM1.mp4','E:/a.mp4，D:/b.txt',
  '看D:/a.mp4\u0085','看D:/a.mp4\u2028','请看：ERROR: E:/x.mp4',
])('拒绝嵌入命令、设备和歧义路径 %s',value=>expect(mp4(value)).toBeUndefined());

it('引号内的逗号属于文件名',()=>{
  expect(mp4('请看“E:/素材/一，二.mp4”。')?.path).toBe('E:/素材/一，二.mp4');
});

it.each(['wav','FLAC','mp3'])('binds adjacent audio paths %s once without leaking prose',ext=>{
 const path='E:/音频/one two.'+ext;
 expect(mp4('听听'+path+'。')?.path).toBe(path);
 expect(mp4('“'+path+'”')?.path).toBe(path);
 expect(mp4(path+'.tmp')).toBeUndefined();
 expect(mp4(path+' E:/x.mp4')).toBeUndefined();
});
