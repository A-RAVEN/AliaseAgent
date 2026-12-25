
# 2026-12-26 执行记录

基线 f83a284。release_pre26 独立前审后，按 design.md 末节修订历史来源、实际路由及判据。当前壳补三项文件与链接拒绝，GROUP_DEFAULT 不能用于宣称全量，中断保留未结束标志。release_blind26 和 release_score26 分别核对题意和判据，澄清重算清单、错端口只读、同名拒写保持中文引号和换行、受控清理与证据边界。三人复核通过。1.7.0 本机历史资源、build/ffmpeg-win64.zip、dotnet、Cargo 和原 dev 40052 均存在，未操作正式版或寻求登录。

## 验收前实施专项审计

主审与 rel26_impl 对照原判据、代码和测试。逐项分析如下。

- 硬编码。08 认可。原准备脚本独立散列进入 windows_decoder.json，壳嵌入同份库存，Program 在自检前解析布局。新版本改名仍校验。仅原生与 Web 来源可用 AssetSource，最终目录始终完整验，历史导入不能给出当前目录结论。合成库存重建六种，覆盖异位副本和额外组件。
- 测试过拟合。10 初审拦下方法仍有登记但下游删除、直接返回 unknown 反例。加 Rust 语法树分派及转发校验与反例，不触发有副作用的方法，不从目录反推预期。
- 应试式开发。10 使用 ceacc43 冻结时的旧参数名和必填项，另验实际帮助与新版 CLI。旧扩展按原测试顺序转录，换名、同数替换、增加、删除和重复都不能靠数目过关。11 修订旧指南关于隔离配置冲突。
- 跑分作弊。09 恢复原断线条件，独立运行与定向均不报全量。构建后绑定目录和内容，逐阶段记录退出码与漏跑，制品变化失败。
- 规格投机。11 夹具独立回执注明来源，不用隔离目录、历史脚本、模拟模型、受控函数或启动候选代替真实用户。未取得实际系统信号、移动端、净机和安装运行结论。
- 操纵验收。09、15 复核关闭适配器，等待所有回调并传递错误。用例原错误、中断和清理失败独立保留。

首审 08 无阻断，先做独立的包库存项。其余问题在复核前不放行。

复核确认 09、11、15 的上述修订生效。10 另发现上层明确拒绝会遮蔽下游，改为合并后排除明确拒绝并加负例，rel26_impl 复核通过。首轮 08 的 pack3.log 只到编译完成，父进程错误流 g433:534 在 scripts/build_windows_release.ps1:123 报 No bundled license or notice for Rust dependency midly 0.5.3.，即 midly 0.5.3 缺单独文本的失败，清单 Cargo.toml.orig 指明 Unlicense，两个本地标准全文散列一致，详见设计补充。

- build/repair-26/routes3.log 为当前 CLI 二进制单测 11 项通过，静态路由仅覆盖分派、特定转发及客户端组合，未批量调用有副作用的方法。group3.log 为受控检查器 10 项通过，preflight3.log 是实际 npm 全量入口被筛选时退出 1，未运行浏览器。检查日志时第一次 Select-String 未指明参数报错，已用原日志确认拒绝条件，不重跑。
- build/audit-1225-general/catalog3-* 保存唯一开发版 16706 的回执。原 CLI 实际目录 66+63、帮助、五个反例通过。错误端口、非对象和重名拒绝分别退出 3、2、4，stdout 空。新建「验收 · 目录读回 1226」保存及另次读取保留中文、引号与换行，workspace.inspect matched=true，dirty=false。build/repair-26/catalog3.png 同窗，proc2b、hash2b 和 catalog3-ping 标明 dev 身份，未另开实例。原版 tools=[read_file] 附带默认本地音频分析，留给下一项按契约核对选择语义，不据此宣称工具权限已修复。模板保留。

release_pre26 对许可补充设计复核通过。标准文本从本机 memchr-2.8.4 的 UNLICENSE 取，和 byteorder-lite-0.1.0 一致。仅补精确声明，保留未知声明报错。

许可补充实施专项。rel26_impl 复核拦下 UNLICENSED 和空白文本反例，现限定完整文件名并检查内容，复核通过。保留原有授权类型与其他缺件失败，不按 crate 名、版本或本机缓存路径分支，不删依赖，不缩小构建工作量，不隐藏首次失败，没有改动放行标准。准备通过真实候选的清单和实际文本散列核实。

## 文件检查与验收

build/repair-26/pack3b.log 记录构建命令 scripts/build_windows_release.ps1 -Version 1.8.0-audit.1 -OutputRoot build/repair-26/candidate -CargoTargetDirectory build/repair-26/release-target -ReuseAssetsFrom 本机历史 1.7.0 目录 -Offline（参数用绝对路径）。原生和 Web 静态资产取该来源，核心、CLI、壳、脚本、解码器由当前构建提供。保留 MSB3277 WindowsBase 版本警告。parts3.json、check3.log 核对来源、补入全文、解码器及接受模式的清单和 CLI 散列。571 文件通过，清单 521850B74BDB9341E3CB8F7AEF5BAD460A8F6CCBA07E77C39B98ED31B74466B8。dot3.log 为 ReleaseLaunchLayoutTests 32 项通过，ALIASAGENT_CHECK_RELEASE_DIRECTORY 指向同一候选，壳预检读取目录，重建清单的齐件、缺件、错位、额外同名、替换、未知组件分别走两个检查入口。不安装、不运行候选、不声明发布版已验收。

用户仍用原模板入口，无新增步骤。检查器给出来源、失败及退出码，未把未运行的旧冒烟、浏览器全套、手机或真实信号投递计为通过。

独立后审 rele_post26 查出历史移动子入口可能单独留无标识报告，以及检查期间覆盖 dist 可改变服务内容。复核追加专项，对应 11 规格投机与 09 跑分、操纵验收风险。子入口在接触配置和设备前拒绝（reject3.log 退出 1），父入口只为该子进程传递标记。默认、历史和 stage5 独立回执均有来源，四文件语法检查通过。group.mjs 的响应只使用启动时实际散列的内存字节。同长替换后新散列改变、旧服务保持原字节，group3b.log 1 项通过，未改变用例输入或缩减范围。旧参数名及必填集断言不证明全部参数类型及下游业务效果。

rele_post26 复核两项关闭，允许归档。全量构建散列与启动时不符则失败，运行期间固定已核实快照。严格校验通过。
