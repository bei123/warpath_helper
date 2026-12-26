import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';

import 'backend.dart';
import 'telemetry.dart';

const _panel = Color(0xFF181C20);
const _panelRaised = Color(0xFF20262C);
const _line = Color(0xFF2C343C);
const _text = Color(0xFFE8E2D6);
const _muted = Color(0xFF9AA3AD);
const _gold = Color(0xFFD4A24A);
const _green = Color(0xFF6FBF8A);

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
  String _stats = '高0 中0 低0';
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
            _stats = '高${row['high'] ?? 0} 中${row['mid'] ?? 0} 低${row['low'] ?? 0}';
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
    return DecoratedBox(
      decoration: BoxDecoration(
        color: _panel,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: _line),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(22, 18, 22, 18),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text('蛋糕冲分', style: TextStyle(color: _gold, fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 1.1)),
            const SizedBox(height: 8),
            Text(_status, style: const TextStyle(color: _text, fontSize: 14)),
            const SizedBox(height: 6),
            Text('区域 $_region', style: const TextStyle(color: _muted)),
            Text(_stats, style: const TextStyle(color: _green)),
            if (_speed.isNotEmpty) Text(_speed, style: const TextStyle(color: _muted)),
            const SizedBox(height: 16),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                FilledButton(onPressed: _busy ? null : () => _runOnce(['--cake-select'], '请在屏幕上框选区域'), child: const Text('框选游戏区域')),
                OutlinedButton(onPressed: _busy ? null : () => _runOnce(['--cake-template', '1'], '请框选高价值蛋糕'), child: const Text('截取高价值')),
                OutlinedButton(onPressed: _busy ? null : () => _runOnce(['--cake-template', '2'], '请框选中价值蛋糕'), child: const Text('截取中价值')),
                OutlinedButton(onPressed: _busy ? null : () => _runOnce(['--cake-template', '3'], '请框选低价值蛋糕'), child: const Text('截取低价值')),
              ],
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                FilledButton(onPressed: _busy ? null : () => _watch(click: false), child: const Text('开始检测')),
                FilledButton(onPressed: _busy ? null : () => _watch(click: true), child: const Text('开始点击')),
                OutlinedButton(onPressed: _watching || _busy ? _stop : null, child: const Text('停止')),
              ],
            ),
            const SizedBox(height: 16),
            const Text(
              '局时约 30 秒。高价值 6 分优先全点，没有高价值时再点同档的中低价值。开始检测后，游戏区域上会画出识别方框，并跟着蛋糕下落。测试视频请重新框选播放区域。点击中可按 F8 暂停，F9 或停止结束。把鼠标移到左上角也会紧急停止。',
              style: TextStyle(color: _muted, height: 1.45),
            ),
            if (_watching) ...[
              const SizedBox(height: 10),
              Text(_clicking ? '正在点击，检测框仍显示在游戏区域上。' : '已暂停点击，检测框仍显示在游戏区域上。', style: const TextStyle(color: _gold)),
            ],
            const Spacer(),
            DecoratedBox(
              decoration: BoxDecoration(color: _panelRaised, borderRadius: BorderRadius.circular(10)),
              child: const Padding(
                padding: EdgeInsets.all(12),
                child: Text('模板请只框一整颗蛋糕，尽量贴边，不要带太多背景。', style: TextStyle(color: _muted)),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
