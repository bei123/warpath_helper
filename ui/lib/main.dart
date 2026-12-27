import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter/services.dart';

import 'backend.dart';
import 'data_page.dart';
import 'cake_page.dart';
import 'quiz_page.dart';
import 'telemetry.dart';
import 'update.dart';

const _bg = Color(0xFF101214);
const _panel = Color(0xFF181C20);
const _panelRaised = Color(0xFF20262C);
const _line = Color(0xFF2C343C);
const _text = Color(0xFFE8E2D6);
const _muted = Color(0xFF9AA3AD);
const _gold = Color(0xFFD4A24A);
const _goldDim = Color(0xFF8C6A2E);
const _green = Color(0xFF6FBF8A);
const _red = Color(0xFFD36B5A);
const _logBg = Color(0xFF0C0E10);

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const WarpathApp());
}

class WarpathApp extends StatelessWidget {
  const WarpathApp({super.key});

  @override
  Widget build(BuildContext context) {
    const scheme = ColorScheme.dark(
      primary: _gold,
      onPrimary: Color(0xFF1A1408),
      secondary: _green,
      surface: _panel,
      onSurface: _text,
      error: _red,
      outline: _line,
    );
    return MaterialApp(
      title: '战火勋章助手',
      debugShowCheckedModeBanner: false,
      locale: const Locale('zh', 'CN'),
      supportedLocales: const [Locale('zh', 'CN')],
      localizationsDelegates: const [
        GlobalMaterialLocalizations.delegate,
        GlobalWidgetsLocalizations.delegate,
        GlobalCupertinoLocalizations.delegate,
      ],
      theme: ThemeData(
        colorScheme: scheme,
        useMaterial3: true,
        scaffoldBackgroundColor: _bg,
        fontFamily: 'Segoe UI',
        textTheme: const TextTheme(
          headlineSmall: TextStyle(
            color: _text,
            fontSize: 22,
            fontWeight: FontWeight.w600,
            letterSpacing: 0.4,
          ),
          titleMedium: TextStyle(
            color: _text,
            fontSize: 15,
            fontWeight: FontWeight.w600,
          ),
          bodyMedium: TextStyle(color: _text, fontSize: 13.5, height: 1.4),
          bodySmall: TextStyle(color: _muted, fontSize: 12, height: 1.4),
        ),
        inputDecorationTheme: InputDecorationTheme(
          filled: true,
          fillColor: _panelRaised,
          hintStyle: const TextStyle(color: Color(0xFF7D868F), fontSize: 12.5),
          labelStyle: const TextStyle(color: _muted),
          contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          border: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: _line),
          ),
          enabledBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: _line),
          ),
          focusedBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: _gold, width: 1.2),
          ),
          disabledBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: Color(0xFF242A30)),
          ),
        ),
        snackBarTheme: SnackBarThemeData(
          backgroundColor: _panelRaised,
          contentTextStyle: const TextStyle(color: _text),
          behavior: SnackBarBehavior.floating,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
        ),
      ),
      home: const HomeShell(),
    );
  }
}

class HomeShell extends StatefulWidget {
  const HomeShell({super.key});

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  int _tab = 0;
  BackendLaunch? _launch;
  String _version = currentAppVersion();
  bool _checkingUpdate = false;
  bool _updating = false;

  @override
  void initState() {
    super.initState();
    _launch = BackendRunner.locate();
    if (!Platform.environment.containsKey('FLUTTER_TEST')) {
      unawaited(startTelemetry());
      unawaited(_checkUpdate(silent: true));
    }
  }

  @override
  void dispose() {
    stopTelemetry();
    super.dispose();
  }

  Future<void> _checkUpdate({required bool silent}) async {
    if (_checkingUpdate || _updating) return;
    setState(() => _checkingUpdate = true);
    try {
      final result = await checkAppUpdate();
      if (!mounted) return;
      setState(() => _version = result.current);
      if (silent && result.current == '0.0.0') {
        return;
      }
      if (!result.available || result.latest == null) {
        if (!silent) {
          ScaffoldMessenger.of(context).showSnackBar(
            SnackBar(content: Text(result.latest == null ? '暂时无法检查更新' : '当前已是最新版本 ${result.current}')),
          );
        }
        return;
      }
      final latest = result.latest!;
      final go = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          backgroundColor: _panel,
          title: Text('发现新版本 ${latest.version}'),
          content: Text(latest.notes.isEmpty ? '当前版本 ${result.current}，是否现在更新？' : latest.notes),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('稍后')),
            TextButton(onPressed: () => Navigator.pop(context, true), child: const Text('立即更新')),
          ],
        ),
      );
      if (go == true && mounted) {
        await _installUpdate(latest);
      }
    } catch (_) {
      if (!silent && mounted) {
        ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('检查更新失败')));
      }
    } finally {
      if (mounted) setState(() => _checkingUpdate = false);
    }
  }

  Future<void> _installUpdate(AppUpdate latest) async {
    setState(() => _updating = true);
    var progress = 0.0;
    var applying = false;
    StateSetter? setDialogState;
    unawaited(showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) {
        return StatefulBuilder(
          builder: (context, setState) {
            setDialogState = setState;
            return AlertDialog(
              backgroundColor: _panel,
              title: Text(applying ? '正在启动安装程序…' : '正在更新到 ${latest.version}'),
              content: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  LinearProgressIndicator(value: progress <= 0 ? null : progress, color: _gold),
                  const SizedBox(height: 12),
                  Text('${(progress * 100).clamp(0, 100).toStringAsFixed(0)}%', style: const TextStyle(color: _muted)),
                ],
              ),
            );
          },
        );
      },
    ));
    try {
      final setup = await downloadAppUpdate(latest, (value) {
        progress = value;
        setDialogState?.call(() {});
      });
      applying = true;
      setDialogState?.call(() {});
      await BackendRunner.stopForUpdate();
      await launchAppUpdate(setup, latest.version);
      exit(0);
    } catch (err) {
      if (mounted) {
        Navigator.of(context, rootNavigator: true).pop();
        ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('更新失败：$err')));
      }
    } finally {
      if (mounted) setState(() => _updating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(22, 18, 22, 20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: SingleChildScrollView(
                      scrollDirection: Axis.horizontal,
                      child: Row(
                        children: [
                          _TabButton(label: '往死里刷！！', selected: _tab == 0, onTap: () => setState(() => _tab = 0)),
                          const SizedBox(width: 8),
                          _TabButton(label: '数据分析', selected: _tab == 1, onTap: () => setState(() => _tab = 1)),
                          const SizedBox(width: 8),
                          _TabButton(label: '联盟竞答', selected: _tab == 2, onTap: () => setState(() => _tab = 2)),
                          const SizedBox(width: 8),
                          _TabButton(label: '蛋糕冲分', selected: _tab == 3, onTap: () => setState(() => _tab = 3)),
                        ],
                      ),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Text('版本 $_version', style: const TextStyle(color: _muted, fontSize: 12.5)),
                  const SizedBox(width: 8),
                  TextButton(
                    onPressed: _checkingUpdate || _updating ? null : () => _checkUpdate(silent: false),
                    child: Text(_checkingUpdate ? '检查中' : '检查更新'),
                  ),
                ],
              ),
              const SizedBox(height: 14),
              Expanded(
                child: Stack(
                  children: [
                    Offstage(
                      offstage: _tab != 0,
                      child: TickerMode(
                        enabled: _tab == 0,
                        child: const ControlPage(),
                      ),
                    ),
                    Offstage(
                      offstage: _tab != 1,
                      child: TickerMode(
                        enabled: _tab == 1,
                        child: DataPage(launch: _launch),
                      ),
                    ),
                    Offstage(
                      offstage: _tab != 2,
                      child: TickerMode(
                        enabled: _tab == 2,
                        child: QuizPage(launch: _launch),
                      ),
                    ),
                    Offstage(
                      offstage: _tab != 3,
                      child: TickerMode(
                        enabled: _tab == 3,
                        child: CakePage(launch: _launch),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _TabButton extends StatelessWidget {
  const _TabButton({required this.label, required this.selected, required this.onTap});

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: selected ? const Color(0xFF2A2418) : _panel,
      borderRadius: BorderRadius.circular(10),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(10),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: selected ? _gold : _line),
          ),
          child: Text(
            label,
            style: TextStyle(color: selected ? _gold : _text, fontWeight: FontWeight.w600),
          ),
        ),
      ),
    );
  }
}

enum RunMode { inspect, rounds, loop }

class ControlPage extends StatefulWidget {
  const ControlPage({super.key});

  @override
  State<ControlPage> createState() => _ControlPageState();
}

class _ControlPageState extends State<ControlPage> with WidgetsBindingObserver {
  final _target = TextEditingController();
  final _rounds = TextEditingController(text: '1');
  final _keep = TextEditingController();
  final _logScroll = ScrollController();
  final _runner = BackendRunner();
  final _logs = <String>[];

  BackendLaunch? _launch;
  RunMode _mode = RunMode.rounds;
  bool _manual = false;
  bool _background = false;
  bool _bgSync = true;
  bool _bgCursor = false;
  bool _waitEmpty = false;
  bool _busy = false;
  bool _stopRequested = false;
  bool _elevationNeeded = false;
  String _status = '就绪';

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _launch = BackendRunner.locate();
    if (_launch == null) {
      _append('未找到 warpath_helper.exe。开发时请先 cargo build --release，发行包请确认后端和界面在同一目录');
      _status = '后端缺失';
    } else {
      _append('后端 ${_launch!.executable.path}');
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.detached) {
      unawaited(_runner.stop());
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_runner.stop());
    _target.dispose();
    _rounds.dispose();
    _keep.dispose();
    _logScroll.dispose();
    super.dispose();
  }

  void _append(String line) {
    AppLog.add(line);
    if (!mounted) {
      return;
    }
    if (line.contains('管理员权限')) {
      _elevationNeeded = true;
    }
    setState(() {
      _logs.add(line);
      if (_logs.length > 800) {
        _logs.removeRange(0, _logs.length - 800);
      }
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_logScroll.hasClients) {
        _logScroll.jumpTo(_logScroll.position.maxScrollExtent);
      }
    });
  }

  List<String>? _buildArgs({required bool probe, required bool test}) {
    if (test) {
      return ['--test'];
    }
    final args = <String>[];
    if (probe) {
      args.add('--probe');
    } else {
      switch (_mode) {
        case RunMode.inspect:
          args.addAll(['--rounds', '0']);
        case RunMode.rounds:
          final rounds = int.tryParse(_rounds.text.trim());
          if (rounds == null || rounds <= 0) {
            _append('轮数必须是正整数');
            return null;
          }
          args.addAll(['--rounds', '$rounds']);
        case RunMode.loop:
          args.add('--loop');
      }
    }
    final target = _target.text.trim();
    if (target.isNotEmpty) {
      args.addAll(['--target', target]);
    }
    final keepText = _keep.text.trim();
    if (keepText.isNotEmpty) {
      final keep = int.tryParse(keepText);
      if (keep == null || keep < 0) {
        _append('预备役下限必须是非负整数');
        return null;
      }
      args.addAll(['--keep', '$keep']);
    }
    if (_manual) args.add('--manual');
    if (_waitEmpty) args.add('--wait-empty');
    if (_background) {
      args.add('--background');
      if (_bgSync) args.add('--bg-sync');
      if (_bgCursor) args.add('--bg-cursor');
    }
    return args;
  }

  Future<void> _start({bool probe = false, bool test = false}) async {
    final launch = _launch ?? BackendRunner.locate();
    if (launch == null) {
      _append('未找到后端程序');
      return;
    }
    final args = _buildArgs(probe: probe, test: test);
    if (args == null) {
      return;
    }
    setState(() {
      _launch = launch;
      _busy = true;
      _stopRequested = false;
      _elevationNeeded = false;
      _status = probe
          ? '探测中'
          : test
              ? '样例识别中'
              : '运行中';
    });
    _append('启动 ${args.join(' ')}');
    if (!test) {
      _append(_background ? '后台模式会自动查找游戏窗口，按住 F10 或点停止可结束' : '将自动查找游戏窗口；如未切到前台，请在 5 秒内点一下游戏。按住 F10 或点停止可结束');
    }
    try {
      await _runner.start(
        launch: launch,
        args: args,
        onLine: _append,
        onExit: (code) {
          if (!mounted) return;
          setState(() {
            _busy = false;
            if (code == 0) {
              _status = '已结束';
            } else if (_stopRequested) {
              _status = '已停止';
            } else {
              _status = '失败 ($code)';
            }
          });
          _append('进程退出，代码 $code');
          if (_elevationNeeded) {
            unawaited(_offerElevatedRestart());
          }
        },
      );
    } catch (err) {
      if (!mounted) {
        return;
      }
      setState(() {
        _busy = false;
        _status = '启动失败';
      });
      _append('启动失败 $err');
    }
  }

  Future<void> _stop() async {
    _stopRequested = true;
    _append('正在停止后端');
    await _runner.stop();
  }

  Future<void> _offerElevatedRestart() async {
    if (!mounted) {
      return;
    }
    final restart = await showDialog<bool>(
      context: context,
      builder: (context) {
        return AlertDialog(
          backgroundColor: _panel,
          title: const Text('需要管理员权限', style: TextStyle(color: _text)),
          content: const Text(
            '游戏当前以管理员权限运行，助手没有同样权限，所以无法点击。可以关闭游戏和启动器后用普通权限重开，或以管理员身份重新启动助手。',
            style: TextStyle(color: _muted, height: 1.45),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const Text('稍后处理'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const Text('以管理员身份重启'),
            ),
          ],
        );
      },
    );
    if (restart == true) {
      await _relaunchElevated();
    }
  }

  Future<void> _relaunchElevated() async {
    final exe = Platform.resolvedExecutable;
    try {
      final result = await Process.run(
        'powershell',
        [
          '-NoProfile',
          '-Command',
          'try { Start-Process -FilePath ${_psQuote(exe)} -Verb RunAs -ErrorAction Stop | Out-Null; exit 0 } catch { exit 1 }',
        ],
      );
      if (result.exitCode == 0) {
        exit(0);
      }
      _append('未完成管理员重启，当前窗口保持打开');
    } catch (err) {
      _append('无法以管理员身份重启 $err');
    }
  }

  String _psQuote(String value) => "'${value.replaceAll("'", "''")}'";

  Future<void> _copyLogs() async {
    if (_logs.isEmpty) {
      return;
    }
    await Clipboard.setData(ClipboardData(text: _logs.join('\n')));
    if (!mounted) {
      return;
    }
    ScaffoldMessenger.of(context).showSnackBar(
      const SnackBar(content: Text('日志已复制'), duration: Duration(seconds: 1)),
    );
  }

  Color get _statusColor {
    if (_launch == null || _status == '启动失败' || _status == '后端缺失') {
      return _red;
    }
    if (_busy) {
      return _gold;
    }
    if (_status.startsWith('失败') || _status.startsWith('启动失败')) {
      return _red;
    }
    if (_status.startsWith('已停止')) {
      return _muted;
    }
    return _green;
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Header(
          status: _status,
          statusColor: _statusColor,
          backendReady: _launch != null,
        ),
        const SizedBox(height: 18),
        Expanded(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(width: 408, child: _buildForm()),
              const SizedBox(width: 16),
              Expanded(child: _buildLog()),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildForm() {
    return _Panel(
      child: Column(
        children: [
          Expanded(
            child: Scrollbar(
              child: ListView(
                padding: const EdgeInsets.fromLTRB(18, 14, 18, 12),
                children: [
                  const _SectionLabel('任务'),
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      _ModeTile(
                        label: '只识别',
                        selected: _mode == RunMode.inspect,
                        enabled: !_busy,
                        onTap: () => setState(() => _mode = RunMode.inspect),
                      ),
                      const SizedBox(width: 8),
                      _ModeTile(
                        label: '指定轮数',
                        selected: _mode == RunMode.rounds,
                        enabled: !_busy,
                        onTap: () => setState(() => _mode = RunMode.rounds),
                      ),
                      const SizedBox(width: 8),
                      _ModeTile(
                        label: '持续循环',
                        selected: _mode == RunMode.loop,
                        enabled: !_busy,
                        onTap: () => setState(() => _mode = RunMode.loop),
                      ),
                    ],
                  ),
                  const SizedBox(height: 10),
                  TextField(
                    controller: _rounds,
                    enabled: !_busy && _mode == RunMode.rounds,
                    keyboardType: TextInputType.number,
                    inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                    decoration: const InputDecoration(labelText: '轮数'),
                  ),
                  const SizedBox(height: 14),
                  const _SectionLabel('目标'),
                  const SizedBox(height: 8),
                  TextField(
                    controller: _target,
                    enabled: !_busy,
                    decoration: const InputDecoration(
                      labelText: '指挥官昵称',
                      hintText: '不含联盟前缀；留空则使用样例图中的默认目标',
                    ),
                  ),
                  const SizedBox(height: 8),
                  TextField(
                    controller: _keep,
                    enabled: !_busy,
                    keyboardType: TextInputType.number,
                    inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                    decoration: const InputDecoration(
                      labelText: '保留预备役',
                      hintText: '留空表示不限制',
                    ),
                  ),
                  const SizedBox(height: 14),
                  const _SectionLabel('选项'),
                  const SizedBox(height: 4),
                  _ToggleRow(
                    title: '手动点选目标',
                    value: _manual,
                    enabled: !_busy,
                    onChanged: (v) => setState(() => _manual = v),
                  ),
                  _ToggleRow(
                    title: '两队清零后再补兵',
                    value: _waitEmpty,
                    enabled: !_busy,
                    onChanged: (v) => setState(() => _waitEmpty = v),
                  ),
                  _ToggleRow(
                    title: '后台模式',
                    subtitle: '窗口可被遮挡，但不能最小化',
                    value: _background,
                    enabled: !_busy,
                    onChanged: (v) => setState(() {
                      _background = v;
                      if (v) {
                        _bgSync = true;
                      } else {
                        _bgCursor = false;
                      }
                    }),
                  ),
                  _ToggleRow(
                    title: '同步窗口消息',
                    value: _bgSync,
                    enabled: !_busy && _background,
                    onChanged: (v) => setState(() => _bgSync = v),
                  ),
                  _ToggleRow(
                    title: '后台点击时对齐光标',
                    value: _bgCursor,
                    enabled: !_busy && _background,
                    onChanged: (v) => setState(() => _bgCursor = v),
                  ),
                  const SizedBox(height: 10),
                  const Text(
                    '开始后会自动查找游戏窗口。前台若未能自动切换，请在 5 秒内点一下游戏。运行中按住 F10 或点停止都会结束。',
                    style: TextStyle(color: _muted, fontSize: 12, height: 1.4),
                  ),
                ],
              ),
            ),
          ),
          Container(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 16),
            decoration: const BoxDecoration(
              border: Border(top: BorderSide(color: _line)),
            ),
            child: Column(
              children: [
                Row(
                  children: [
                    Expanded(
                      child: _ActionButton(
                        label: '开始',
                        icon: Icons.play_arrow_rounded,
                        filled: true,
                        color: _gold,
                        foreground: const Color(0xFF1A1408),
                        onPressed: _busy ? null : () => _start(),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: _ActionButton(
                        label: '停止',
                        icon: Icons.stop_rounded,
                        filled: true,
                        color: _busy ? _red : _panelRaised,
                        foreground: _busy ? Colors.white : _muted,
                        onPressed: _busy ? _stop : null,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(
                      child: _ActionButton(
                        label: '探测',
                        icon: Icons.radar,
                        onPressed: _busy ? null : () => _start(probe: true),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: _ActionButton(
                        label: '样例识别',
                        icon: Icons.image_search_outlined,
                        onPressed: _busy ? null : () => _start(test: true),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildLog() {
    return _Panel(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 14, 10, 10),
            child: Row(
              children: [
                const Text('运行日志', style: TextStyle(color: _text, fontSize: 15, fontWeight: FontWeight.w600)),
                const SizedBox(width: 10),
                Text(
                  '${_logs.length} 行',
                  style: const TextStyle(color: _muted, fontSize: 12),
                ),
                const Spacer(),
                TextButton(
                  onPressed: _logs.isEmpty ? null : _copyLogs,
                  child: const Text('复制全部'),
                ),
                TextButton(
                  onPressed: _logs.isEmpty ? null : () => setState(_logs.clear),
                  child: const Text('清空'),
                ),
              ],
            ),
          ),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(14, 0, 14, 14),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: _logBg,
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: _line),
                ),
                child: _logs.isEmpty
                    ? const Center(
                        child: Text('还没有日志', style: TextStyle(color: _muted)),
                      )
                    : Scrollbar(
                        controller: _logScroll,
                        child: SingleChildScrollView(
                          controller: _logScroll,
                          padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
                          child: SelectableText(
                            _logs.join('\n'),
                            style: const TextStyle(
                              fontFamily: 'Consolas',
                              fontSize: 13,
                              height: 1.45,
                              color: Color(0xFFD7DDD4),
                            ),
                          ),
                        ),
                      ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({
    required this.status,
    required this.statusColor,
    required this.backendReady,
  });

  final String status;
  final Color statusColor;
  final bool backendReady;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        Container(
          width: 38,
          height: 38,
          decoration: BoxDecoration(
            color: const Color(0xFF2A2418),
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: _goldDim),
          ),
          child: const Icon(Icons.military_tech_outlined, color: _gold, size: 22),
        ),
        const SizedBox(width: 12),
        const Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('战火勋章助手', style: TextStyle(color: _text, fontSize: 22, fontWeight: FontWeight.w600, letterSpacing: 0.4)),
            SizedBox(height: 2),
            Text('海军训练与进攻控制台', style: TextStyle(color: _muted, fontSize: 12)),
          ],
        ),
        const SizedBox(width: 16),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
          decoration: BoxDecoration(
            color: statusColor.withOpacity(0.12),
            borderRadius: BorderRadius.circular(999),
            border: Border.all(color: statusColor.withOpacity(0.45)),
          ),
          child: Row(
            children: [
              Container(
                width: 7,
                height: 7,
                decoration: BoxDecoration(color: statusColor, shape: BoxShape.circle),
              ),
              const SizedBox(width: 7),
              Text(status, style: TextStyle(color: statusColor, fontSize: 12.5, fontWeight: FontWeight.w600)),
            ],
          ),
        ),
        const Spacer(),
        Text(
          backendReady ? 'Rust 后端已连接' : '后端未就绪',
          style: TextStyle(color: backendReady ? _muted : _red, fontSize: 12.5),
        ),
      ],
    );
  }
}

class _Panel extends StatelessWidget {
  const _Panel({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: _panel,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: _line),
      ),
      child: child,
    );
  }
}

class _SectionLabel extends StatelessWidget {
  const _SectionLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Text(
      text,
      style: const TextStyle(
        color: _gold,
        fontSize: 12,
        fontWeight: FontWeight.w700,
        letterSpacing: 1.1,
      ),
    );
  }
}

class _ModeTile extends StatelessWidget {
  const _ModeTile({
    required this.label,
    required this.selected,
    required this.enabled,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final bool enabled;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Expanded(
      child: Material(
        color: selected ? const Color(0xFF2A2418) : _panelRaised,
        borderRadius: BorderRadius.circular(10),
        child: InkWell(
          onTap: enabled ? onTap : null,
          borderRadius: BorderRadius.circular(10),
          child: Container(
            height: 36,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: selected ? _gold : _line),
            ),
            child: Text(
              label,
              style: TextStyle(
                color: !enabled
                    ? _muted
                    : selected
                        ? _gold
                        : _text,
                fontSize: 13,
                fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _ToggleRow extends StatelessWidget {
  const _ToggleRow({
    required this.title,
    required this.value,
    required this.enabled,
    required this.onChanged,
    this.subtitle,
  });

  final String title;
  final String? subtitle;
  final bool value;
  final bool enabled;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 1),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: TextStyle(color: enabled ? _text : _muted, fontSize: 13.5),
                ),
                if (subtitle != null)
                  Text(subtitle!, style: const TextStyle(color: _muted, fontSize: 11.5)),
              ],
            ),
          ),
          Switch(
            value: value,
            onChanged: enabled ? onChanged : null,
            activeColor: _gold,
            inactiveThumbColor: _muted,
            inactiveTrackColor: _panelRaised,
          ),
        ],
      ),
    );
  }
}

class _ActionButton extends StatelessWidget {
  const _ActionButton({
    required this.label,
    required this.icon,
    required this.onPressed,
    this.filled = false,
    this.color,
    this.foreground,
  });

  final String label;
  final IconData icon;
  final VoidCallback? onPressed;
  final bool filled;
  final Color? color;
  final Color? foreground;

  @override
  Widget build(BuildContext context) {
    final enabled = onPressed != null;
    final bg = filled ? (color ?? _gold) : _panelRaised;
    final fg = foreground ?? (filled ? const Color(0xFF1A1408) : _text);
    return SizedBox(
      height: 42,
      child: FilledButton.icon(
        onPressed: onPressed,
        icon: Icon(icon, size: 18),
        label: Text(label),
        style: FilledButton.styleFrom(
          backgroundColor: enabled ? bg : _panelRaised,
          foregroundColor: enabled ? fg : _muted,
          disabledBackgroundColor: _panelRaised,
          disabledForegroundColor: _muted,
          elevation: 0,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(10),
            side: filled ? BorderSide.none : const BorderSide(color: _line),
          ),
        ),
      ),
    );
  }
}
