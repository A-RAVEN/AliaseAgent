using System.Diagnostics;

namespace AliasAgent.Desktop;

/// <summary>
/// 核心 stdout/stderr 的排水链路（change `core-health-watchdog` D5 / 任务 6.1 / 6.2）。
///
/// 为什么单开一层：2026-11-29 假死的两个候选机制之一是 **stdout 背压** —— 壳的读取
/// 循环里同步写日志、写盘一慢读取就停，管道写满后核心的 `print` 堵死事件循环。
/// 这里把「读」与「写」彻底拆开：
///
///   读取线程（<see cref="CoreLauncher"/> 的泵）只做 `ReadAsync` + 解码 + `Enqueue`，
///   永不碰磁盘；
///   写盘线程（本类的专用后台 `Thread`）只做 `sink(line)`（生产 = `ShellLogger.Write`）；
///   队列**有界**，满时**丢最旧**并累计 <see cref="DroppedCount"/>；
///   丢弃计数**周期性**写进壳日志（可见降级：砍内容必须可见）。
///
/// 队列容量 [CapacityLines] 的出处：正常核心的日志速率实测是每轮几条到几十条，1024 行
/// 约等于「消费彻底停摆 1 秒以上」才会开始丢；单行上限实测 < 8KB（工具结果预览按
/// `spill.preview_chars=1000` 头尾各留），最坏内存 ≈ 8MB，与产品既有 4KB 读缓冲同一
/// 数量级。它是**内部缓冲上限**（不是用户可调阈值），所以不新增配置键。
///
/// 丢弃计数的上报周期**复用心跳周期**（`CoreHealthConfig.DefaultHeartbeatIntervalMs`），
/// 不另造第二个周期数。
/// </summary>
public sealed class CoreOutputDrain : IDisposable
{
    /// <summary>有界队列的行数上限（推导见类型注释）。</summary>
    public const int CapacityLines = 1024;

    /// <summary>丢弃计数的上报周期（复用心跳周期的缺省值，不另造数）。</summary>
    public const int DropReportIntervalMs = CoreHealthConfig.DefaultHeartbeatIntervalMs;

    private readonly object _gate = new();
    private readonly Queue<string> _queue = new();
    private readonly Action<string> _sink;
    private readonly Action<string> _selfLog;
    private readonly int _capacity;
    private readonly int _reportIntervalMs;
    private readonly Thread _writer;

    private bool _stopping;
    private bool _disposed;
    private long _dropped;
    private long _droppedSinceReport;
    private long _written;
    private long _sinkFailures;
    private string? _lastLine;
    private DateTime _lastReportAt = DateTime.MinValue;

    /// <summary>
    /// 排水器。
    /// </summary>
    /// <param name="sink">真正的落点（生产 = 壳日志；测试 = 记录器 / 慢消费 / 抛错）。</param>
    /// <param name="selfLog">排水器自己的告警落点（丢弃计数、写失败）。生产传同一个 sink；
    /// 它在排水器内部只被**写盘线程**调用，所以不会递归进队列。</param>
    public CoreOutputDrain(
        Action<string> sink,
        Action<string>? selfLog = null,
        int? capacity = null,
        int? reportIntervalMs = null)
    {
        _sink = sink ?? throw new ArgumentNullException(nameof(sink));
        _selfLog = selfLog ?? sink;
        _capacity = capacity ?? CapacityLines;
        _reportIntervalMs = reportIntervalMs ?? DropReportIntervalMs;
        _writer = new Thread(WriterLoop)
        {
            IsBackground = true,
            Name = "AliasAgent.CoreOutputDrain",
        };
        _writer.Start();
    }

    /// <summary>排水中被丢弃的行数（>0 即可见降级；测试断言它必须是真实计数）。</summary>
    public long DroppedCount => Interlocked.Read(ref _dropped);

    /// <summary>已写出的行数。</summary>
    public long WrittenCount => Interlocked.Read(ref _written);

    /// <summary>写盘失败次数（写失败只影响日志完整性）。</summary>
    public long SinkFailures => Interlocked.Read(ref _sinkFailures);

    /// <summary>最近一行（核心启动失败对话框要它；与写盘速度无关）。</summary>
    public string? LastLine
    {
        get
        {
            lock (_gate) return _lastLine;
        }
    }

    /// <summary>当前队列长度（测试观察「慢消费时队列真的攒起来了」）。</summary>
    public int PendingCount
    {
        get
        {
            lock (_gate) return _queue.Count;
        }
    }

    /// <summary>
    /// 交给排水器一行。**永不阻塞读取线程**：队列满就丢最旧的一条（计数可见）。
    /// </summary>
    public void Enqueue(string line)
    {
        lock (_gate)
        {
            if (_disposed) return;
            _lastLine = line;
            if (_queue.Count >= _capacity)
            {
                _queue.Dequeue();
                Interlocked.Increment(ref _dropped);
                _droppedSinceReport++;
            }

            _queue.Enqueue(line);
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>排空并停掉写盘线程（最多等 <paramref name="timeout"/>）。</summary>
    public async Task FlushAsync(TimeSpan timeout)
    {
        var deadline = DateTime.UtcNow + timeout;
        while (true)
        {
            int pending;
            lock (_gate) pending = _queue.Count + (_writing ? 1 : 0);
            if (pending == 0) return;
            if (DateTime.UtcNow >= deadline) return;
            await Task.Delay(10).ConfigureAwait(false);
        }
    }

    private bool _writing;

    private void WriterLoop()
    {
        while (true)
        {
            string? line = null;
            string? dropReport = null;
            lock (_gate)
            {
                while (_queue.Count == 0 && !_stopping)
                {
                    dropReport = TakeDropReportLocked();
                    if (dropReport != null) break;
                    Monitor.Wait(_gate, _reportIntervalMs);
                    dropReport = TakeDropReportLocked();
                    if (dropReport != null) break;
                }

                if (dropReport == null)
                {
                    if (_queue.Count == 0 && _stopping) return;
                    if (_queue.Count > 0)
                    {
                        line = _queue.Dequeue();
                        _writing = true;
                    }
                }
            }

            if (dropReport != null)
            {
                TrySelfLog(dropReport);
                continue;
            }

            if (line != null)
            {
                try
                {
                    _sink(line);
                    Interlocked.Increment(ref _written);
                }
                catch (Exception e)
                {
                    // 写盘失败（磁盘满 / 权限）**只**影响日志完整性：继续读、继续写下一行，
                    // 计数可见（任务 6.2：不影响核心的读取与生命周期管理）。
                    var failures = Interlocked.Increment(ref _sinkFailures);
                    if (failures == 1 || failures % 100 == 0)
                    {
                        TrySelfLog($"[shell] 排水写盘失败（第 {failures} 次，日志完整性受损）：{e.GetType().Name}: {e.Message}");
                    }
                }
                finally
                {
                    lock (_gate)
                    {
                        _writing = false;
                        Monitor.PulseAll(_gate);
                    }
                }
            }

            lock (_gate) dropReport = TakeDropReportLocked();
            if (dropReport != null) TrySelfLog(dropReport);
        }
    }

    private string? TakeDropReportLocked()
    {
        if (_droppedSinceReport == 0) return null;
        var now = DateTime.UtcNow;
        if ((now - _lastReportAt).TotalMilliseconds < _reportIntervalMs) return null;
        var dropped = _droppedSinceReport;
        _droppedSinceReport = 0;
        _lastReportAt = now;
        return $"[shell] {CoreHealthText.DrainDroppedReport}：本次丢 {dropped} 行" +
               $"（累计 {Interlocked.Read(ref _dropped)} 行）；" +
               "消费跟不上，日志有缺行 —— 核心不受影响（专用线程 + 有界队列 + 丢最旧）";
    }

    private void TrySelfLog(string line)
    {
        try
        {
            _selfLog(line);
        }
        catch
        {
            // 自己的告警也写不进去：保持静默，绝不反压读取线程。
        }
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed) return;
            _stopping = true;
            Monitor.PulseAll(_gate);
        }

        try
        {
            _writer.Join(TimeSpan.FromSeconds(2));
        }
        catch
        {
            // 线程停不下来不影响退出。
        }

        lock (_gate)
        {
            _disposed = true;
            _queue.Clear();
        }
    }
}
