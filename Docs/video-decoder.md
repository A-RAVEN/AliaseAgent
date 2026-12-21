# Windows 视频解码组件

解码器共用两个并发名额。等候和运行时均可取消，退出并回收子进程后释放名额。FFmpeg 输出媒体字节或逐帧报告的序号前进时，重新计算 25 秒的失联保护。重复报告和无关日志不能延长等待。单次选帧保留 96 MiB 原始 RGB 缓冲和 12 MiB 编码图片上限，超出时缩小页面。私有文件只缓存定位信息及共享时间轴，其保留量以单个最大输入的 32 MiB 为上限。每成员单独缓存最近一页，发送时再核对来源、权限、可用上下文和 48 MiB 网关请求边界。

开发和发布构建由 `scripts/prepare_video_decoder.ps1` 校验并提取 [imageio-ffmpeg 0.6.0 Windows x64 wheel](https://pypi.org/project/imageio-ffmpeg/0.6.0/#files) 中的 Gyan FFmpeg 7.1 essentials。脚本固定归档和可执行文件的 SHA-256，离线构建复用 build/ffmpeg-win64.zip。仅在 Windows x64 核心运行独立进程，客户端不安装、不联网下载。原始视频保存在核心数据根。

FFmpeg © FFmpeg developers，构建包含 GPL 组件。运行 tools/ffmpeg.exe -L 查看随二进制提供的许可声明，-buildconf 查看配置。参见 [GNU GPL](https://www.gnu.org/licenses/gpl-3.0.html)、[FFmpeg 源代码](https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz)和 [Gyan 构建说明](https://www.gyan.dev/ffmpeg/builds/)。对外分发前需按实际构建配套提供许可证和对应完整源码。
