# Windows 音频与音乐依赖获取指南

对应[五项提案](RoadMap.md)和[模块边界](audio-modules.md)。这里列的是可选来源和建议组合。已核对项目工具、上游清单、包索引与部分文件响应头，未安装新库、下载权重或运行推理。下列版本是此次查到的候选，实际引入时再锁定版本及校验值。

## 先做无需模型下载的部分

| 用途 | 获取位置 | 在项目中怎样使用 |
|---|---|---|
| 解码、声道转换、响度、剪辑、混音 | [现有准备脚本](../scripts/prepare_video_decoder.ps1)从 [imageio-ffmpeg 0.6.0](https://pypi.org/project/imageio-ffmpeg/0.6.0/#files) 的 Windows x64 wheel 提取 FFmpeg 7.1 | 仓库 tools/ffmpeg.exe 和 build/ffmpeg-win64.zip 的 SHA-256 均与脚本吻合。构建可离线复用。已核对本机有 atrim、aresample、astats、silencedetect、ebur128、loudnorm、amix、acrossfade、equalizer 和 acompressor。沿用[现有分发说明](video-decoder.md) |
| 实信号频谱、起音和节奏特征 | [realfft 3.5.1](https://docs.rs/crate/realfft/3.5.1) 从 crates.io 经 Cargo 取，依赖 [RustFFT](https://docs.rs/crate/rustfft/6.4.1) | 在分析实现包声明 realfft 即可，无需再装独立 FFT 服务。窗函数、节奏候选、相似段检测和声道统计仍须实现。上游 [realfft 清单](https://github.com/HEnquist/realfft/blob/master/Cargo.toml) 标 MIT，[RustFFT 清单](https://github.com/ejmahler/RustFFT/blob/master/Cargo.toml) 标 MIT 或 Apache-2.0 |
| MIDI 文件读写 | [midly 0.5.3](https://docs.rs/crate/midly/0.5.3/source/Cargo.toml)，crates.io 提供，清单标 Unlicense | 只在音乐细读模块使用。把已有音符和速度映射写成 MIDI，不能自行从混音提取音符 |

本机对应的 Cargo 缓存里还没有上述新增库。采用哪一项就在哪个实现库里声明，更新 Cargo.lock 并在有网络的构建步骤预取，再沿用项目离线构建。最终用户无需安装 Rust 或 Python。编辑模块可直接复用 FFmpeg，节拍吸附才依赖音乐分析结果。

## 按功能增加本地模型

文件大小为十进制近似值。模型、推理框架和程序发行包分别计量，不能拿权重大小估算全部安装成本。

| 功能 | 代码和权重从哪里取 | 适配建议 |
|---|---|---|
| 音符与弯音 | [Spotify Basic Pitch](https://github.com/spotify/basic-pitch) 提供[固定提交的 nmp.onnx](https://github.com/spotify/basic-pitch/blob/fa5997af0a8210982619003269994a1be25eddf3/basic_pitch/saved_models/icassp_2022/nmp.onnx)，约 230 KB。也有 [Python 包](https://pypi.org/project/basic-pitch/0.4.0/) | 优先评估官方 ONNX 文件与 Rust 组合。按[原版推理](https://github.com/spotify/basic-pitch/blob/fa5997af0a8210982619003269994a1be25eddf3/basic_pitch/inference.py)核对输入分窗、拼接和音符后处理。先处理清晰单一乐器，保留多音歧义 |
| ONNX 推理 | [ort 2.0.0-rc.15](https://docs.rs/crate/ort/2.0.0-rc.15) 对应 [Microsoft ONNX Runtime 1.31](https://github.com/microsoft/onnxruntime/releases/tag/v1.31.0)。[Windows x64 CPU 压缩包](https://github.com/microsoft/onnxruntime/releases/download/v1.31.0/onnxruntime-win-x64-1.31.0.zip) 约 82.9 MB | Rust 包为候选发布版，绑定与运行库一起锁定。遵循[微软安装说明](https://onnxruntime.ai/docs/install/)检查 VC++ 运行库。按需加载，缺 DLL 时保留基础读写，别让核心启动依赖它 |
| 拍点与小节强拍 | [Beat This! 源码和许可](https://github.com/CPJKU/beat_this#license)、[PyPI](https://pypi.org/project/beat-this/)、[JKU 权重目录](https://cloud.cp.jku.at/index.php/s/7ik4RrBKTS273gp)。[默认 final0.ckpt](https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/final0.ckpt) 约 81 MB | 官方实现依赖 PyTorch。代码及发布权重标 MIT。需要强拍能力时作为可选引擎，先避免把运行环境打进基础包 |
| 人声、鼓、贝斯及其他伴奏 | [Demucs 的维护仓库](https://github.com/adefossez/demucs)、[PyPI](https://pypi.org/project/demucs/)。原版 [HTDemucs 映射](https://github.com/facebookresearch/demucs/blob/main/demucs/remote/htdemucs.yaml)和[权重清单](https://github.com/facebookresearch/demucs/blob/main/demucs/remote/files.txt)对应[约 84 MB 的 .th](https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th) | 这是 PyTorch 权重。按实现版本配套，不能当成 RealVoice 使用的 ONNX 文件。保留立体声，不安装时仍能读原混音 |
| 前奏、副歌等曲式候选 | [All-In-One](https://github.com/mir-aidj/all-in-one)、[PyPI allin1](https://pypi.org/project/allin1/)、[作者发布的权重](https://huggingface.co/taejunkim/allinone/tree/main) | 需评估 PyTorch、分轨和 madmom 在 Windows 的组合。先用本地重复段算法，缺少具体曲式模型时只给重复标记 |
| 声音搜索 | [YAMNet](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) 与 [LAION CLAP](https://huggingface.co/laion/clap-htsat-unfused) | 分别用于样本近邻和文本检索。基础路径可先比较频谱特征。原模型格式不能直接当作 ONNX，且不等同于音乐风格评价 |
| 曲风与乐器特征 | [Essentia 算法库](https://essentia.upf.edu/installing.html)与[MTG 模型目录](https://essentia.upf.edu/models.html)分别提供算法和 Discogs 权重 | [官方许可说明](https://essentia.upf.edu/licensing_information.html)分别列出库及模型条款。MTG 模型默认 CC BY-NC-SA 4.0，另有单独授权渠道。先作技术参考，不纳入默认发行包 |

## 音乐生成仅接入外部服务

AliasAgent 的依赖清单不包含音乐生成大模型、训练或推理框架、权重与部署工具。无需为此评估显卡、安装 Python、下载模型或启动服务。以后即使有人自行在本机部署，应用也只按已配置的外部服务接口调用。未配置时本地分析、编辑、试听和导出照常可用。

## 本地分析与编辑的集成原则

- 新增库、运行时和权重分别记录来源、版本或提交、摘要、许可及体积。发行前对实际分发文件逐项核对。官方 PyTorch 权重与社区转换版本不可混用来源说明。
- 下载和安装由宿主或独立安装包显式处理。模块发现不触发下载，离线时只注册已具备条件的能力。可选引擎缺失、崩溃或停用，聊天和原有本地分析仍可使用。
- 初期建议只引入 realfft。MIDI 导出阶段再加 midly。如果要优先评估一个神经网络，先选有官方 ONNX 的 Basic Pitch。其他 PyTorch 分析引擎通过独立进程按需接入，避免多个框架污染桌面包。
