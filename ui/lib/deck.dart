import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

abstract final class Deck {
  static const bg = Color(0xff0b111a);
  static const panel = Color(0xff131e2b);
  static const field = Color(0xff1b2939);
  static const line = Color(0xff2a3a4c);
  static const text = Color(0xffedf4fc);
  static const muted = Color(0xffa2b3c6);
  static const accent = Color(0xff68dfcd);
  static const active = Color(0xff193a40);
  static const good = Color(0xff8bdfae);
  static const danger = Color(0xffff887b);
  static const ink = Color(0xff082124);
}

class WorkspaceRail extends StatelessWidget {
  const WorkspaceRail(
      {super.key,
      required this.index,
      required this.select,
      required this.compact,
      required this.version,
      required this.update,
      required this.checking});
  final int index;
  final ValueChanged<int> select;
  final bool compact, checking;
  final String version;
  final VoidCallback? update;
  static const labels = ['海军行动', '数据分析', '联盟竞答', '蛋糕冲分'];
  static const icons = [
    Icons.directions_boat_outlined,
    Icons.query_stats_rounded,
    Icons.quiz_outlined,
    Icons.cake_outlined
  ];

  @override
  Widget build(BuildContext context) {
    return Container(
        width: compact ? 76 : 202,
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 22),
        decoration: const BoxDecoration(color: Color(0xff101925), border: Border(right: BorderSide(color: Deck.line))),
        child: Column(children: [
          Row(mainAxisAlignment: MainAxisAlignment.center, children: [
            const Icon(Icons.anchor_rounded, color: Deck.accent, size: 32),
            if (!compact) ...[
              const SizedBox(width: 10),
              const Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text('战火勋章助手', style: TextStyle(fontSize: 17, fontWeight: FontWeight.w700, color: Deck.text)),
                Text('WARPATH',
                    style: TextStyle(fontSize: 10, letterSpacing: 3.4, color: Deck.muted, fontWeight: FontWeight.bold))
              ]),
            ]
          ]),
          const SizedBox(height: 34),
          for (var i = 0; i < labels.length; i++)
            Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Tooltip(
                    message: '${labels[i]}  ·  Ctrl + ${i + 1}',
                    child: Semantics(
                        selected: index == i,
                        button: true,
                        child: Material(
                            color: index == i ? Deck.active : Colors.transparent,
                            borderRadius: BorderRadius.circular(10),
                            child: InkWell(
                                onTap: () => select(i),
                                borderRadius: BorderRadius.circular(10),
                                child: SizedBox(
                                    height: 48,
                                    child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                                      if (!compact) const SizedBox(width: 14),
                                      Icon(icons[i], size: 21, color: index == i ? Deck.accent : Deck.muted),
                                      if (!compact) ...[
                                        const SizedBox(width: 12),
                                        Expanded(
                                            child: Text(labels[i],
                                                style: TextStyle(
                                                    color: index == i ? Deck.accent : Deck.text,
                                                    fontWeight: index == i ? FontWeight.w700 : FontWeight.w500,
                                                    fontSize: 14))),
                                        if (index == i)
                                          const Icon(Icons.chevron_right_rounded, color: Deck.accent, size: 18),
                                        const SizedBox(width: 12)
                                      ],
                                    ]))))))),
          const Spacer(),
          const Divider(color: Deck.line, height: 28),
          if (!compact)
            Text(version == '0.0.0' ? '开发版本' : 'v$version', style: const TextStyle(color: Deck.muted, fontSize: 12)),
          if (compact)
            IconButton(tooltip: '检查更新 · $version', onPressed: update, icon: const Icon(Icons.system_update_alt_rounded))
          else
            TextButton.icon(
                onPressed: update,
                icon: const Icon(Icons.system_update_alt_rounded, size: 16),
                label: Text(checking ? '检查中…' : '检查更新')),
        ]));
  }
}

class PageHeading extends StatelessWidget {
  const PageHeading({super.key, required this.index, required this.ready});
  final int index;
  final bool ready;
  static const titles = ['海军训练与进攻', '战场数据分析', '联盟竞答助手', '蛋糕冲分助手'];
  static const hints = ['选择任务和目标，运行时按住 F10 停止', '配置统计范围，导出 Excel 报表', '检索题库或从游戏画面识别题目', '先检测区域与模板，再开启点击'];
  @override
  Widget build(BuildContext context) => Row(children: [
        Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(titles[index], style: Theme.of(context).textTheme.headlineSmall),
          const SizedBox(height: 4),
          Text(hints[index], style: const TextStyle(fontSize: 13, color: Deck.muted)),
        ])),
        Tooltip(
            message: ready ? '已找到本地后端程序' : '请确认 warpath_helper.exe 与助手在同一目录',
            child: Row(children: [
              Icon(ready ? Icons.check_circle_outline_rounded : Icons.error_outline,
                  size: 16, color: ready ? Deck.good : Deck.danger),
              const SizedBox(width: 6),
              Text(ready ? '后端可用' : '后端缺失', style: const TextStyle(color: Deck.muted, fontSize: 12))
            ]))
      ]);
}

class SignalBanner extends StatelessWidget {
  const SignalBanner({super.key, required this.status, required this.detail, required this.color});
  final String status, detail;
  final Color color;
  @override
  Widget build(BuildContext context) => ClipRRect(
      borderRadius: BorderRadius.circular(16),
      child: Container(
          height: 112,
          decoration: const BoxDecoration(gradient: LinearGradient(colors: [Color(0xff162837), Color(0xff113c46)])),
          child: CustomPaint(
              painter: const _Sonar(),
              child: Padding(
                  padding: const EdgeInsets.fromLTRB(20, 16, 142, 16),
                  child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        Row(children: [
                          Icon(Icons.circle, size: 9, color: color),
                          const SizedBox(width: 9),
                          Expanded(
                              child: Text(status,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(fontSize: 21, fontWeight: FontWeight.bold, color: Deck.text)))
                        ]),
                        const SizedBox(height: 8),
                        Text(detail,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(color: Color(0xffbad0db), fontSize: 13)),
                      ])))));
}

class _Sonar extends CustomPainter {
  const _Sonar();
  @override
  void paint(Canvas canvas, Size size) {
    final c = Offset(size.width - 94, 66);
    final pen = Paint()
      ..color = Deck.accent.withOpacity(.22)
      ..style = PaintingStyle.stroke;
    for (double r = 24; r <= 120; r += 24) {
      canvas.drawCircle(c, r, pen);
    }
    for (var i = 0; i < 12; i++) {
      canvas.drawLine(c, c + Offset.fromDirection(i * math.pi / 6, 119), pen);
    }
    canvas.drawArc(
        Rect.fromCircle(center: c, radius: 112),
        -1.36,
        .95,
        true,
        Paint()
          ..shader = SweepGradient(
                  startAngle: 2 * math.pi - 1.36,
                  endAngle: 2 * math.pi - .41,
                  colors: [Colors.transparent, Deck.accent.withOpacity(.37)])
              .createShader(Rect.fromCircle(center: c, radius: 112)));
    canvas.drawLine(c, c + Offset.fromDirection(-.41, 112), pen..color = Deck.accent);
    for (final delta in [const Offset(-48, -28), const Offset(30, -33), const Offset(62, 18), Offset.zero]) {
      canvas.drawCircle(c + delta, 7, Paint()..color = Deck.accent.withOpacity(.15));
      canvas.drawCircle(c + delta, 2.6, Paint()..color = Deck.accent);
    }
  }

  @override
  bool shouldRepaint(_Sonar oldDelegate) => false;
}

class EventLog extends StatefulWidget {
  const EventLog({super.key, required this.title, required this.lines, required this.clear});
  final String title;
  final List<String> lines;
  final VoidCallback clear;
  @override
  State<EventLog> createState() => _EventLogState();
}

class _EventLogState extends State<EventLog> {
  final scroll = ScrollController();
  final search = TextEditingController();
  bool follow = true;
  @override
  void dispose() {
    scroll.dispose();
    search.dispose();
    super.dispose();
  }

  void bottom() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && follow && scroll.hasClients) scroll.jumpTo(scroll.position.maxScrollExtent);
    });
  }

  @override
  Widget build(BuildContext context) {
    final query = search.text.trim().toLowerCase();
    final visible = query.isEmpty ? widget.lines : widget.lines.where((s) => s.toLowerCase().contains(query)).toList();
    if (follow) bottom();
    return Container(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 14),
        decoration: BoxDecoration(
            color: Deck.panel, borderRadius: BorderRadius.circular(16), border: Border.all(color: Deck.line)),
        child: Column(children: [
          Row(children: [
            const Icon(Icons.terminal_rounded, size: 19, color: Deck.accent),
            const SizedBox(width: 8),
            Expanded(child: Text(widget.title, style: Theme.of(context).textTheme.titleMedium)),
            TextButton(
                onPressed: visible.isEmpty
                    ? null
                    : () async {
                        await Clipboard.setData(ClipboardData(text: visible.join('\n')));
                        if (context.mounted) {
                          ScaffoldMessenger.of(context)
                              .showSnackBar(const SnackBar(content: Text('日志已复制'), duration: Duration(seconds: 1)));
                        }
                      },
                child: Text(query.isEmpty ? '复制全部' : '复制结果')),
            IconButton(
                tooltip: '清空日志',
                icon: const Icon(Icons.delete_outline, size: 19),
                onPressed: widget.lines.isEmpty
                    ? null
                    : () async {
                        final ok = await showDialog<bool>(
                            context: context,
                            builder: (ctx) => AlertDialog(
                                    title: const Text('清空全部日志？'),
                                    content: const Text('不会停止正在运行的任务。'),
                                    actions: [
                                      TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('取消')),
                                      TextButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('清空'))
                                    ]));
                        if (ok == true && mounted) {
                          search.clear();
                          widget.clear();
                        }
                      })
          ]),
          const SizedBox(height: 6),
          TextField(
              controller: search,
              onChanged: (_) => setState(() {}),
              decoration: InputDecoration(
                  isDense: true,
                  hintText: '筛选日志',
                  prefixIcon: const Icon(Icons.search, size: 18),
                  prefixIconConstraints: const BoxConstraints(minWidth: 38),
                  suffixIcon: search.text.isEmpty
                      ? null
                      : IconButton(
                          tooltip: '取消筛选',
                          icon: const Icon(Icons.close, size: 16),
                          onPressed: () => setState(search.clear)))),
          const SizedBox(height: 10),
          Expanded(
              child: Container(
                  width: double.infinity,
                  decoration: BoxDecoration(color: Deck.bg, borderRadius: BorderRadius.circular(10)),
                  child: visible.isEmpty
                      ? Center(
                          child: Text(query.isEmpty ? '任务开始后，运行记录将显示在这里' : '没有匹配的日志',
                              style: const TextStyle(color: Deck.muted)))
                      : Scrollbar(
                          controller: scroll,
                          child: SingleChildScrollView(
                              controller: scroll,
                              padding: const EdgeInsets.all(14),
                              child: SelectableText(visible.join('\n'),
                                  style: const TextStyle(
                                      fontFamily: 'Consolas',
                                      fontSize: 13,
                                      height: 1.65,
                                      color: Color(0xffc5d6e7))))))),
          Row(children: [
            Text('${visible.length} / ${widget.lines.length} 行',
                style: const TextStyle(fontSize: 12, color: Deck.muted)),
            const Spacer(),
            TextButton.icon(
                onPressed: () => setState(() => follow = !follow),
                icon: Icon(follow ? Icons.pause_rounded : Icons.vertical_align_bottom, size: 16),
                label: Text(follow ? '暂停跟随' : '跟随最新'))
          ])
        ]));
  }
}
