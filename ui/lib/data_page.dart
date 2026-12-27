import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';

import 'backend.dart';
import 'deck.dart';
import 'telemetry.dart';

enum DataMode { single, multi, all, kvk }

class DataPage extends StatefulWidget {
  const DataPage({super.key, required this.launch});

  final BackendLaunch? launch;

  @override
  State<DataPage> createState() => _DataPageState();
}

class _DataPageState extends State<DataPage> {
  final _gid = TextEditingController();
  final _gids = TextEditingController();
  final _output = TextEditingController();
  DateTime _current = _defaultDay();
  DateTime _startDate = _defaultDay();
  DateTime _endDate = _defaultDay();
  final _runner = BackendRunner();
  final _logs = <String>[];

  DataMode _mode = DataMode.single;
  bool _busy = false;
  bool _stopRequested = false;
  bool _allServers = false;
  bool _memberAvg = true;
  String _status = '就绪';
  List<Map<String, dynamic>> _seasons = [];
  Map<String, dynamic>? _season;
  List<_ServerChoice> _servers = [];
  _ServerChoice? _server;

  @override
  void initState() {
    super.initState();
    final root = widget.launch?.root.path;
    if (root != null) {
      _output.text = '$root\\warpath_reports';
    }
  }

  @override
  void dispose() {
    _runner.stop();
    _gid.dispose();
    _gids.dispose();
    _output.dispose();
    super.dispose();
  }

  static DateTime _defaultDay() {
    final now = DateTime.now().subtract(const Duration(days: 1));
    return DateTime(now.year, now.month, now.day);
  }

  static String _ymd(DateTime day) {
    final m = day.month.toString().padLeft(2, '0');
    final d = day.day.toString().padLeft(2, '0');
    return '${day.year}$m$d';
  }

  static String _displayDay(DateTime day) {
    final m = day.month.toString().padLeft(2, '0');
    final d = day.day.toString().padLeft(2, '0');
    return '${day.year}-$m-$d';
  }

  Future<void> _pickDate({
    required DateTime current,
    required ValueChanged<DateTime> onPicked,
  }) async {
    final picked = await showDatePicker(
      context: context,
      initialDate: current,
      firstDate: DateTime(2020),
      lastDate: DateTime.now(),
      helpText: '选择日期',
      cancelText: '取消',
      confirmText: '确定',
      builder: (context, child) {
        return Theme(
          data: Theme.of(context).copyWith(
            colorScheme: const ColorScheme.dark(
              primary: Deck.accent,
              onPrimary: Deck.ink,
              surface: Deck.panel,
              onSurface: Deck.text,
            ),
          ),
          child: child!,
        );
      },
    );
    if (picked == null || !mounted) return;
    onPicked(DateTime(picked.year, picked.month, picked.day));
  }

  void _append(String line) {
    AppLog.add(line);
    if (!mounted) return;
    setState(() {
      _logs.add(line);
      if (_logs.length > 800) {
        _logs.removeRange(0, _logs.length - 800);
      }
    });
  }

  Future<Map<String, dynamic>?> _runJson(List<String> args) async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) {
      _append('未找到后端程序');
      return null;
    }
    final lines = <String>[];
    var code = -1;
    try {
      await _runner.start(
        launch: launch,
        args: args,
        onLine: lines.add,
        onExit: (value) => code = value,
      );
    } catch (err) {
      _append('启动失败 $err');
      return null;
    }
    while (_runner.running) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    for (final line in lines) {
      final text = line.trim();
      if (text.startsWith('{')) {
        try {
          return jsonDecode(text) as Map<String, dynamic>;
        } catch (_) {}
      }
    }
    if (code != 0) {
      _append(lines.join('\n'));
    }
    return null;
  }

  Future<void> _loadSeasons() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _stopRequested = false;
      _status = '加载赛季';
    });
    _append('正在拉取赛季列表');
    try {
      final data = await _runJson(['--data', '--data-mode', 'seasons']);
      if (!mounted) return;
      final rows = (data?['seasons'] as List?)?.cast<dynamic>() ?? [];
      setState(() {
        _seasons = rows.map((e) => Map<String, dynamic>.from(e as Map)).toList();
        _season = _seasons.isEmpty ? null : _seasons.first;
        _status = _seasons.isEmpty ? '赛季加载失败' : '就绪';
      });
      if (_season != null) {
        await _loadServers();
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          if (_stopRequested) {
            _status = '已停止';
          }
        });
      }
    }
  }

  Future<void> _loadServers() async {
    final endDay = _season?['end_day'];
    if (endDay == null) return;
    setState(() => _status = '加载场次');
    final data = await _runJson(['--data', '--data-mode', 'servers', '--end-day', '$endDay']);
    if (!mounted) return;
    final map = Map<String, dynamic>.from(data?['servers'] as Map? ?? {});
    final choices = <_ServerChoice>[];
    final keys = map.keys.toList()..sort();
    for (final kind in keys) {
      final list = (map[kind] as List?) ?? [];
      for (final server in list) {
        choices.add(_ServerChoice(kind: kind, server: '$server'));
      }
    }
    setState(() {
      _servers = choices;
      _server = choices.isEmpty ? null : choices.first;
      _status = choices.isEmpty ? '场次加载失败' : '就绪';
    });
  }

  List<String>? _buildArgs() {
    final output = _output.text.trim();
    if (output.isEmpty) {
      _append('请填写输出目录');
      return null;
    }
    final args = <String>['--data', '--output-dir', output];
    switch (_mode) {
      case DataMode.single:
        final gid = int.tryParse(_gid.text.trim());
        if (gid == null) {
          _append('公会ID必须是数字');
          return null;
        }
        if (_startDate.isAfter(_endDate)) {
          _append('开始日期不能晚于结束日期');
          return null;
        }
        args.addAll([
          '--data-mode',
          'single',
          '--gid',
          '$gid',
          '--current-date',
          _ymd(_current),
          '--start-date',
          _ymd(_startDate),
          '--end-date',
          _ymd(_endDate),
        ]);
      case DataMode.multi:
        final gids = _gids.text.trim();
        if (gids.isEmpty) {
          _append('请输入公会ID列表');
          return null;
        }
        if (_startDate.isAfter(_endDate)) {
          _append('开始日期不能晚于结束日期');
          return null;
        }
        args.addAll([
          '--data-mode',
          'multi',
          '--gids',
          gids,
          '--current-date',
          _ymd(_current),
          '--start-date',
          _ymd(_startDate),
          '--end-date',
          _ymd(_endDate),
        ]);
      case DataMode.all:
        args.addAll([
          '--data-mode',
          'all',
          '--current-date',
          _ymd(_current),
        ]);
      case DataMode.kvk:
        final endDay = _season?['end_day'];
        if (endDay == null) {
          _append('请先加载并选择赛季');
          return null;
        }
        args.addAll(['--data-mode', 'kvk', '--end-day', '$endDay']);
        if (_allServers) {
          args.add('--all-servers');
        } else if (_server == null) {
          _append('请选择场次，或勾选导出全部场次');
          return null;
        } else {
          args.addAll(['--server', _server!.server]);
        }
        args.addAll(['--member-avg', _memberAvg && !_allServers ? 'true' : 'false']);
    }
    return args;
  }

  Future<void> _start() async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) {
      _append('未找到后端程序');
      return;
    }
    final args = _buildArgs();
    if (args == null) return;
    setState(() {
      _busy = true;
      _stopRequested = false;
      _status = '分析中';
    });
    _append('启动 ${args.join(' ')}');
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
        },
      );
    } catch (err) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _status = '启动失败';
      });
      _append('启动失败 $err');
    }
  }

  Future<void> _stop() async {
    _stopRequested = true;
    _append('正在停止数据分析');
    await _runner.stop();
  }

  Future<void> _browse() async {
    try {
      final result = await Process.run('powershell', [
        '-NoProfile',
        '-Command',
        "Add-Type -AssemblyName System.Windows.Forms; \$d = New-Object System.Windows.Forms.FolderBrowserDialog; if (\$d.ShowDialog() -eq 'OK') { \$d.SelectedPath }",
      ]);
      final path = result.stdout.toString().trim();
      if (path.isNotEmpty) {
        setState(() => _output.text = path);
      }
    } catch (err) {
      _append('无法打开目录选择 $err');
    }
  }

  String _kindCn(String kind) {
    final low = kind.toLowerCase();
    if (low.startsWith('legend')) return '传奇${kind.substring(6)}';
    if (low.startsWith('gold')) return '黄金${kind.substring(4)}';
    return kind;
  }

  @override
  Widget build(BuildContext context) {
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(width: 460, child: _buildForm()),
        const SizedBox(width: 16),
        Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          SignalBanner(
              status: _status,
              detail: '${['单个公会', '多个公会', '全服联盟', '赛季战场'][_mode.index]}   /   Excel 报表',
              color: _status.contains('失败') ? Deck.danger : Deck.accent),
          const SizedBox(height: 16),
          Expanded(child: _buildLog()),
        ])),
      ],
    );
  }

  Widget _buildForm() {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: Deck.panel,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Deck.line),
      ),
      child: Column(
        children: [
          Expanded(
            child: ListView(
              padding: const EdgeInsets.fromLTRB(18, 14, 18, 12),
              children: [
                const Text('分析模式',
                    style:
                        TextStyle(color: Deck.accent, fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 1.1)),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    _modeChip('单个公会', DataMode.single),
                    _modeChip('多个公会', DataMode.multi),
                    _modeChip('全服联盟', DataMode.all),
                    _modeChip('赛季战场', DataMode.kvk),
                  ],
                ),
                const SizedBox(height: 14),
                if (_mode != DataMode.kvk) ...[
                  _dateField(
                    label: '成员名单日期',
                    value: _current,
                    onPicked: (day) => setState(() => _current = day),
                  ),
                  const Padding(
                    padding: EdgeInsets.only(top: 6, bottom: 8),
                    child: Text(
                      '按这一天的公会成员名单做统计。开始/结束日期是战绩区间，可以和名单日期不同。',
                      style: TextStyle(color: Deck.muted, fontSize: 11.5, height: 1.35),
                    ),
                  ),
                ],
                if (_mode == DataMode.single || _mode == DataMode.multi) ...[
                  _dateField(
                    label: '开始日期',
                    value: _startDate,
                    onPicked: (day) => setState(() => _startDate = day),
                  ),
                  const SizedBox(height: 8),
                  _dateField(
                    label: '结束日期',
                    value: _endDate,
                    onPicked: (day) => setState(() => _endDate = day),
                  ),
                  const SizedBox(height: 8),
                ],
                if (_mode == DataMode.single)
                  TextField(
                    controller: _gid,
                    enabled: !_busy,
                    decoration: const InputDecoration(labelText: '公会ID'),
                  ),
                if (_mode == DataMode.multi)
                  TextField(
                    controller: _gids,
                    enabled: !_busy,
                    decoration: const InputDecoration(labelText: '多个公会ID，用逗号分隔'),
                  ),
                if (_mode == DataMode.kvk) ...[
                  Row(
                    children: [
                      Expanded(
                        child: DropdownButtonFormField<Map<String, dynamic>>(
                          value: _season,
                          items: _seasons
                              .map(
                                (row) => DropdownMenuItem(
                                  value: row,
                                  child: Text('${row['start_day']} - ${row['end_day']}  ${row['kvkname'] ?? ''}'),
                                ),
                              )
                              .toList(),
                          onChanged: _busy
                              ? null
                              : (value) async {
                                  setState(() {
                                    _season = value;
                                    _busy = true;
                                    _stopRequested = false;
                                  });
                                  try {
                                    await _loadServers();
                                  } finally {
                                    if (mounted) setState(() => _busy = false);
                                  }
                                },
                          decoration: const InputDecoration(labelText: '赛季'),
                        ),
                      ),
                      const SizedBox(width: 8),
                      TextButton(onPressed: _busy ? null : _loadSeasons, child: const Text('刷新赛季')),
                    ],
                  ),
                  const SizedBox(height: 8),
                  DropdownButtonFormField<_ServerChoice>(
                    value: _server,
                    items: _servers
                        .map(
                          (item) => DropdownMenuItem(
                            value: item,
                            child: Text('${_kindCn(item.kind)}  ·  ${item.server}'),
                          ),
                        )
                        .toList(),
                    onChanged: _busy || _allServers ? null : (value) => setState(() => _server = value),
                    decoration: const InputDecoration(labelText: '场次'),
                  ),
                  SwitchListTile(
                    contentPadding: EdgeInsets.zero,
                    title: const Text('导出该结束日下全部场次', style: TextStyle(color: Deck.text, fontSize: 13.5)),
                    value: _allServers,
                    activeColor: Deck.accent,
                    onChanged: _busy ? null : (v) => setState(() => _allServers = v),
                  ),
                  SwitchListTile(
                    contentPadding: EdgeInsets.zero,
                    title: const Text('计算联盟成员场均', style: TextStyle(color: Deck.text, fontSize: 13.5)),
                    subtitle: const Text('按 GID 拉取成员数据，较慢', style: TextStyle(color: Deck.muted, fontSize: 11.5)),
                    value: _memberAvg,
                    activeColor: Deck.accent,
                    onChanged: _busy || _allServers ? null : (v) => setState(() => _memberAvg = v),
                  ),
                ],
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _output,
                        enabled: !_busy,
                        decoration: const InputDecoration(labelText: '输出目录'),
                      ),
                    ),
                    const SizedBox(width: 8),
                    TextButton(onPressed: _busy ? null : _browse, child: const Text('浏览')),
                  ],
                ),
                const SizedBox(height: 12),
              ],
            ),
          ),
          Container(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 16),
            decoration: const BoxDecoration(border: Border(top: BorderSide(color: Deck.line))),
            child: Row(
              children: [
                Expanded(
                  child: FilledButton(
                    onPressed: _busy ? null : _start,
                    style: FilledButton.styleFrom(backgroundColor: Deck.accent, foregroundColor: Deck.ink),
                    child: Text(_mode == DataMode.all
                        ? '获取全服联盟数据'
                        : _mode == DataMode.kvk
                            ? '导出赛季战场 Excel'
                            : '开始分析'),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: FilledButton(
                    onPressed: _busy ? _stop : null,
                    style: FilledButton.styleFrom(
                      backgroundColor: _busy ? Deck.danger : Deck.field,
                      foregroundColor: _busy ? Colors.white : Deck.muted,
                    ),
                    child: const Text('停止'),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _dateField({
    required String label,
    required DateTime value,
    required ValueChanged<DateTime> onPicked,
  }) {
    return InkWell(
      onTap: _busy ? null : () => _pickDate(current: value, onPicked: onPicked),
      borderRadius: BorderRadius.circular(10),
      child: InputDecorator(
        decoration: InputDecoration(
          labelText: label,
          suffixIcon: Icon(Icons.calendar_month, color: _busy ? Deck.muted : Deck.accent),
        ),
        child: Text(
          _displayDay(value),
          style: TextStyle(color: _busy ? Deck.muted : Deck.text, fontSize: 13.5),
        ),
      ),
    );
  }

  Widget _modeChip(String label, DataMode mode) {
    final selected = _mode == mode;
    return ChoiceChip(
      label: Text(label),
      selected: selected,
      onSelected: _busy
          ? null
          : (_) async {
              setState(() => _mode = mode);
              if (mode == DataMode.kvk && _seasons.isEmpty) {
                await _loadSeasons();
              }
            },
      selectedColor: Deck.active,
      labelStyle: TextStyle(color: selected ? Deck.accent : Deck.text),
      side: BorderSide(color: selected ? Deck.accent : Deck.line),
      backgroundColor: Deck.field,
    );
  }

  Widget _buildLog() => EventLog(
        title: '分析日志',
        lines: _logs,
        clear: () => setState(_logs.clear),
      );
}

class _ServerChoice {
  const _ServerChoice({required this.kind, required this.server});
  final String kind;
  final String server;

  @override
  bool operator ==(Object other) => other is _ServerChoice && other.kind == kind && other.server == server;

  @override
  int get hashCode => Object.hash(kind, server);
}
