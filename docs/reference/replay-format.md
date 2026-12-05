# 断箭录像解包速查

适用范围为游戏 1.3.0、录像格式 1。游戏保存的 `.replay.zip` 是普通 ZIP。默认目录为 `%USERPROFILE%\AppData\LocalLow\SteelBalalaikaStudio\BrokenArrow\Downloads\Replays`。需要专精和击毁明细时可直接按比赛号请求回放 API。下载地址、响应差异和两场校验见[实测记录](../validation/replay-1.3.0-timeline.md)。

## 从 ZIP 读一条击毁

下面的脚本只使用 Python 标准库。保存为 `read_replay.py` 后运行 `python read_replay.py 文件.replay.zip`。它检查清单版本，打印比赛号、实际客户端版本、击毁条数及首条事件。型号为游戏单位 ID。

```python
import json
import sys
from zipfile import ZipFile

with ZipFile(sys.argv[1]) as archive:
    manifest = json.loads(archive.read("manifest.json"))
    if manifest["formatVersion"] != 1:
        raise ValueError("Unsupported replay format")
    model = json.loads(archive.read(manifest["replayModelPath"]))

details = model["Details"]
deaths = details["UnitDeaths"]
def unit_type(net_id):
    unit = details["Units"].get(str(net_id))
    return details["UnitInfos"][unit["InfoIndex"]]["UnitId"] if unit else None

print(model["Id"], model["ClientVersion"], len(deaths))
for event in deaths[:1]:
    seconds = event["Time"] - details["FightStatistic"]["StartTime"]
    print(seconds, unit_type(event["KillerNetId"]), unit_type(event["VictimNetId"]))
```

`metadataPath` 指向比赛及地图信息，`playersPath` 指向玩家与席位，`replayModelPath` 指向含摘要和战报明细的模型。专精在 `Summary.Participants[].Specs`，Base64 解码后每字节为一个专精 ID。单位实例键为 `NetId`，`InfoIndex` 是从零开始的配置下标，`ClientId` 用于关联玩家。转交后的控制者归属仍待验证。

## 从二进制读取轨迹

读 `manifest.streamPath` 指定的成员。外层按 protobuf wire format 遍历，每个重复的字段 1 是一条长度限定的消息。消息内字段 2 是回放起点后的毫秒，省略时取 0；字段 3 是载荷。按文件顺序处理同一毫秒内的消息。

| 载荷前缀（十六进制） | 已验证的读法 |
|---|---|
| `D2 00` | 跳过前缀和两字节小端长度，读 varint、长度限定的类型名。类型为 `Unit` 时，随后两个 ZigZag varint 是实例号和所有者，后续长度限定消息的字段 1 是型号。 |
| `D6` | 两字节小端长度后依次为帧号、服务器时钟、实体数（varint）。各实体为 ZigZag 实例号和一字节掩码。低三位控制 XYZ，中四位控制四元数分量，最高位控制三个缩放分量。置位分量依序读取小端 float32。掩码为零时再读子类型，1 或 2 带父实例号和全部分量，0 无变换。每一轴沿用此前的观测，首个样本缺轴应记为未知。 |
| `D4 00` | 长度后的消息字段 1 是被移除的对象实例号。阵亡与击毁者取 `UnitDeaths`；两类事件可能相隔数十秒。 |
| `D1 00` | 实体同步批次（`NetworkUnitValuesSync`）。两字节小端长度后为实体数（varint），各实体为 ZigZag 实例号、属性数（varint），每条属性为 1 字节属性号（`0xff` 后跟 2 字节扩展头，实测为 `0x00 0xff`）和长度限定的载荷。属性 `0x0a`（通道 10，单位命令）中字段 1 为 `22`（`0x16`）时是防空雷达开关命令：字段 2 首字节 `bit 0` 表示雷达开启（`0x01` 移动防空开、`0x03` 固定部署 SAM 开）或关闭（`0x00`/`0x02`），单位出生默认关闭。其余命令、开火、命中和视野语义仍待验证。 |

位置属于父实体的局部坐标。还原地图轨迹需要保留父子关系，并在同一帧合成世界变换。`manifest.checkpointsPath` 的 `checkpoints[]` 给出 `TimeMs`、`Path` 与 `MessageCount`，可用独立快照与最近一条先行流坐标交叉校验。战报时间为 Unix 秒，先减 `FightStatistic.StartTime`；与回放毫秒对齐时，用同实例的生成记录逐场估算偏移。两场样本的偏移分别约 59.96 和 59.08 秒。
