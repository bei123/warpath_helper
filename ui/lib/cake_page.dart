import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';

import 'backend.dart';
import 'deck.dart';
import 'telemetry.dart';

class CakePage extends StatefulWidget {
  const CakePage({super.key, required this.launch});

  final BackendLaunch? launch;

  @override
  State<CakePage> createState() => _CakePageState();
}

class _CakePageState extends State<CakePage> {
  final _runner = BackendRunner();
  bool _busy = false;
  bool _watching = false;
  bool _clicking = false;
  String _status = '先框选蛋糕区域，再截取三种蛋糕';
  String _region = '未选择';
  List<int> _counts = [0, 0, 0];
  String _speed = '';

  @override
  void initState() {
    super.initState();
    _loadConfig();
  }

  @override
  void dispose() {
    _runner.stop();
    super.dispose();
  }

  File? _configFile() {
    final root = widget.launch?.root.path;
    if (root == null) return null;
    return File('$root\\cake_config.json');
  }

  void _loadConfig() {
    final file = _configFile();
    if (file == null || !file.existsSync()) return;
    try {
      final data = jsonDecode(file.readAsStringSync());
      final region = data is Map ? data['region'] : null;
      if (region is Map && (region['width'] ?? 0) >= 8) {
        _region = '${region['left']},${region['top']}  ${region['width']}x${region['height']}';
        _status = '已恢复上次区域，请确认蛋糕模板';
      }
    } catch (_) {}
  }

  Future<void> _runOnce(List<String> args, String pending) async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) {
      setState(() => _status = '未找到后端程序');
      return;
    }
    if (_runner.running) {
      await _runner.stop();
    }
    setState(() {
      _busy = true;
      _status = pending;
    });
    try {
      await _runner.start(
        launch: launch,
        args: args,
        onLine: _onLine,
        onExit: (code) {
          if (!mounted) return;
          setState(() {
            _busy = false;
            _watching = false;
            _clicking = false;
            _loadConfig();
            if (_status == pending) {
              _status = code == 0 ? '完成' : '失败 ($code)';
            }
          });
        },
      );
    } catch (err) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _status = '启动失败';
      });
    }
  }

  Future<void> _watch({required bool click}) async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) {
      setState(() => _status = '未找到后端程序');
      return;
    }
    if (_runner.running) {
      await _runner.stop();
    }
    setState(() {
      _busy = true;
      _watching = true;
      _clicking = click;
      _status = click ? '冲分中：高6 / 中3 / 低1' : '正在识别蛋糕';
    });
    try {
      await _runner.start(
        launch: launch,
        args: [
          '--cake-loop',
          if (click) '--cake-click',
        ],
        onLine: _onLine,
        onExit: (code) {
          if (!mounted) return;
          setState(() {
            _busy = false;
            _watching = false;
            _clicking = false;
            if (_status.startsWith('冲分') || _status.startsWith('正在识别')) {
              _status = code == 0 ? '已停止' : '识别失败 ($code)';
            }
          });
        },
      );
    } catch (err) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _watching = false;
        _clicking = false;
        _status = '启动失败';
      });
    }
  }

  void _onLine(String line) {
    if (!mounted) return;
    AppLog.add(line);
    final text = line.trim();
    if (text.startsWith('CAKE_REGION ')) {
      final parts = text.substring(12).split(RegExp(r'\s+'));
      if (parts.length == 4) {
        setState(() {
          _region = '${parts[0]},${parts[1]}  ${parts[2]}x${parts[3]}';
          _status = '已选择区域，请再截取三种蛋糕';
        });
      }
      return;
    }
    if (text.startsWith('CAKE ')) {
      try {
        final row = jsonDecode(text.substring(5));
        if (row is Map) {
          setState(() {
            _counts = [
              for (final key in ['high', 'mid', 'low']) (row[key] as int?) ?? 0
            ];
            final ms = row['ms'];
            _speed = ms == null ? '' : '识别 ${ms}ms';
            if (row['clicking'] is bool) {
              _clicking = row['clicking'] as bool;
            }
          });
        }
      } catch (_) {}
      return;
    }
    if (text.isEmpty || text.startsWith('已点击')) return;
    if (text.startsWith('note: run with') || text.startsWith('stack backtrace:')) return;
    if (!mounted) return;
    setState(() => _status = text);
  }

  Future<void> _stop() async {
    setState(() => _status = '正在停止');
    await _runner.stop();
  }

  @override
  Widget build(BuildContext context) {
    const kinds = ['高价值', '中价值', '低价值'];
    const points = [6, 3, 1];
    const colors = [Color(0xffffcc7c), Deck.accent, Color(0xff91b8ff)];
    Widget section(String label) => Padding(
        padding: const EdgeInsets.only(bottom: 12),
        child: Text(label, style: const TextStyle(color: Deck.accent, fontSize: 14, fontWeight: FontWeight.bold)));
    Widget card(Widget child) => Container(
        padding: const EdgeInsets.all(20),
        decoration: BoxDecoration(
            color: Deck.panel, borderRadius: BorderRadius.circular(16), border: Border.all(color: Deck.line)),
        child: child);
    return Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      SizedBox(
          width: 410,
          child: card(Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Expanded(
                child: ListView(children: [
              section('01   游戏区域'),
              Text(_region, style: const TextStyle(color: Deck.muted, fontSize: 13)),
              const SizedBox(height: 10),
              OutlinedButton.icon(
                  icon: const Icon(Icons.crop_free, size: 18),
                  onPressed: _busy ? null : () => _runOnce(['--cake-select'], '请在屏幕上框选区域'),
                  label: const Text('框选游戏区域')),
              const Divider(height: 36, color: Deck.line),
              section('02   采集模板'),
              const Text('每次只框一整颗蛋糕，尽量贴边，减少背景干扰。', style: TextStyle(color: Deck.muted, height: 1.6)),
              for (var i = 0; i < 3; i++)
                Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Row(children: [
                      Icon(Icons.cake_outlined, color: colors[i], size: 20),
                      const SizedBox(width: 10),
                      Expanded(child: Text('${kinds[i]}  ·  ${points[i]} 分')),
                      OutlinedButton(
                          onPressed: _busy ? null : () => _runOnce(['--cake-template', '${i + 1}'], '请框选${kinds[i]}蛋糕'),
                          child: Text('截取${kinds[i]}'))
                    ])),
            ])),
            const Divider(height: 32, color: Deck.line),
            section('03   运行'),
            Row(children: [
              Expanded(
                  child:
                      OutlinedButton(onPressed: _busy ? null : () => _watch(click: false), child: const Text('开始检测'))),
              const SizedBox(width: 10),
              Expanded(
                  child: FilledButton(onPressed: _busy ? null : () => _watch(click: true), child: const Text('开始点击')))
            ]),
            const SizedBox(height: 10),
            OutlinedButton.icon(
                onPressed: _busy ? _stop : null, icon: const Icon(Icons.stop_rounded), label: const Text('停止'))
          ]))),
      const SizedBox(width: 16),
      Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SignalBanner(
            status: _watching ? (_clicking ? '点击中' : '仅检测') : (_busy ? '设置中' : '待机'),
            detail: _status,
            color: _watching ? Deck.good : Deck.accent),
        const SizedBox(height: 16),
        Expanded(
            child: card(ListView(children: [
          Row(children: [
            Text(_watching ? '实时识别' : '最近一次识别', style: Theme.of(context).textTheme.titleMedium),
            const Spacer(),
            Text(_speed, style: const TextStyle(color: Deck.muted))
          ]),
          const SizedBox(height: 18),
          Row(children: [
            for (var i = 0; i < 3; i++)
              Expanded(
                  child: Container(
                      margin: EdgeInsets.only(right: i == 2 ? 0 : 10),
                      padding: const EdgeInsets.all(14),
                      decoration: BoxDecoration(color: Deck.field, borderRadius: BorderRadius.circular(12)),
                      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                        Text(kinds[i], style: TextStyle(color: colors[i], fontSize: 13)),
                        const SizedBox(height: 6),
                        Text('${_counts[i]}', style: const TextStyle(fontSize: 30, fontWeight: FontWeight.w600))
                      ])))
          ]),
          const SizedBox(height: 14),
          const Text('显示画面中识别到的数量，并非累计得分。优先处理高价值蛋糕。', style: TextStyle(color: Deck.muted, height: 1.6)),
          const Divider(height: 40, color: Deck.line),
          Text('快捷操作', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 12),
          for (final item in const [('F8', '暂停或恢复点击'), ('F9', '结束检测与点击'), ('鼠标移至屏幕左上角', '紧急停止点击')])
            Padding(
                padding: const EdgeInsets.symmetric(vertical: 6),
                child: Row(children: [
                  Text(item.$2),
                  const Spacer(),
                  Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                      decoration: BoxDecoration(color: Deck.field, borderRadius: BorderRadius.circular(6)),
                      child: Text(item.$1, style: const TextStyle(color: Deck.muted, fontSize: 12)))
                ]))
        ])))
      ]))
    ]);
  }
}
