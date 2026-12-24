import Foundation

/// Pure-Swift PCM audio converter and streaming resampler.
///
/// Handles all formats emitted by `AVAudioEngine` and iOS ReplayKit (`RPSampleBufferType.audioApp`),
/// including big-endian/little-endian signed 16-bit PCM, 32-bit PCM, Float32, interleaved and
/// non-interleaved stereo/multi-channel buffers, downmixing and resampling cleanly to MirrorBridge's
/// canonical wire format: **16,000 Hz, mono (1 ch), signed 16-bit little-endian PCM**.
public enum PcmAudioConverter {
    // MARK: - PCM16LE <-> Float32

    /// Decodes little-endian signed 16-bit PCM bytes into normalized Float32 samples in `[-1.0, 1.0]`.
    public static func pcm16LEToFloat32(_ data: Data) -> [Float] {
        let sampleCount = data.count / 2
        guard sampleCount > 0 else { return [] }

        var output = [Float]()
        output.reserveCapacity(sampleCount)

        data.withUnsafeBytes { raw in
            for i in 0..<sampleCount {
                let offset = i * 2
                let lo = UInt16(raw[offset])
                let hi = UInt16(raw[offset + 1])
                let sample = Int16(bitPattern: lo | (hi << 8))
                output.append(max(-1.0, min(1.0, Float(sample) / 32768.0)))
            }
        }
        return output
    }

    /// Decodes little-endian signed 16-bit PCM bytes into `[Int16]`.
    public static func pcm16LEToInt16(_ data: Data) -> [Int16] {
        let sampleCount = data.count / 2
        guard sampleCount > 0 else { return [] }

        var output = [Int16]()
        output.reserveCapacity(sampleCount)

        data.withUnsafeBytes { raw in
            for i in 0..<sampleCount {
                let offset = i * 2
                let lo = UInt16(raw[offset])
                let hi = UInt16(raw[offset + 1])
                output.append(Int16(bitPattern: lo | (hi << 8)))
            }
        }
        return output
    }

    /// Encodes normalized Float32 samples (`[-1.0, 1.0]`) into signed 16-bit little-endian PCM bytes.
    public static func float32ToPCM16LE(_ samples: [Float]) -> Data {
        guard !samples.isEmpty else { return Data() }
        var data = Data(capacity: samples.count * 2)

        for sample in samples {
            let clamped = max(-1.0, min(1.0, sample.isFinite ? sample : 0.0))
            let intSample: Int16
            if clamped <= -1.0 {
                intSample = Int16.min
            } else if clamped >= 1.0 {
                intSample = Int16.max
            } else {
                let scaled = (clamped * 32767.0).rounded()
                intSample = Int16(max(-32768.0, min(32767.0, scaled)))
            }
            let bits = UInt16(bitPattern: intSample)
            data.append(UInt8(bits & 0xFF))
            data.append(UInt8((bits >> 8) & 0xFF))
        }
        return data
    }

    /// Encodes `[Int16]` samples directly into little-endian PCM bytes.
    public static func int16ToPCM16LE(_ samples: [Int16]) -> Data {
        guard !samples.isEmpty else { return Data() }
        var data = Data(capacity: samples.count * 2)
        for sample in samples {
            let bits = UInt16(bitPattern: sample)
            data.append(UInt8(bits & 0xFF))
            data.append(UInt8((bits >> 8) & 0xFF))
        }
        return data
    }

    // MARK: - Multi-Channel & Endianness Extraction (ReplayKit + AVAudioEngine)

    public enum SampleFormat: Sendable, Equatable {
        case int16(bigEndian: Bool)
        case int32(bigEndian: Bool)
        case float32(bigEndian: Bool)
    }

    /// Extracts mono Float32 samples from an interleaved raw PCM buffer.
    public static func extractMonoFloat32(
        interleavedData data: Data,
        channelCount: Int,
        format: SampleFormat
    ) -> [Float] {
        guard channelCount > 0 else { return [] }
        let bytesPerSample: Int
        switch format {
        case .int16: bytesPerSample = 2
        case .int32, .float32: bytesPerSample = 4
        }

        let bytesPerFrame = bytesPerSample * channelCount
        let frameCount = data.count / bytesPerFrame
        guard frameCount > 0 else { return [] }

        var mono = [Float]()
        mono.reserveCapacity(frameCount)
        let invChannels = 1.0 / Float(channelCount)

        data.withUnsafeBytes { raw in
            for frame in 0..<frameCount {
                let frameBase = frame * bytesPerFrame
                var sum: Float = 0.0
                for ch in 0..<channelCount {
                    let offset = frameBase + ch * bytesPerSample
                    sum += readNormalizedSample(raw: raw, offset: offset, format: format)
                }
                mono.append(max(-1.0, min(1.0, sum * invChannels)))
            }
        }
        return mono
    }

    /// Extracts mono Float32 samples from planar (non-interleaved) raw PCM buffers (one `Data` per channel).
    public static func extractMonoFloat32(
        planarBuffers buffers: [Data],
        format: SampleFormat
    ) -> [Float] {
        guard !buffers.isEmpty else { return [] }
        let bytesPerSample: Int
        switch format {
        case .int16: bytesPerSample = 2
        case .int32, .float32: bytesPerSample = 4
        }

        let frameCount = buffers.map { $0.count / bytesPerSample }.min() ?? 0
        guard frameCount > 0 else { return [] }

        var mono = [Float](repeating: 0.0, count: frameCount)
        let invChannels = 1.0 / Float(buffers.count)

        for buffer in buffers {
            buffer.withUnsafeBytes { raw in
                for frame in 0..<frameCount {
                    let sample = readNormalizedSample(raw: raw, offset: frame * bytesPerSample, format: format)
                    mono[frame] += sample * invChannels
                }
            }
        }

        for i in 0..<frameCount {
            mono[i] = max(-1.0, min(1.0, mono[i]))
        }
        return mono
    }

    /// Downmixes interleaved Float32 samples to mono Float32.
    public static func downmixInterleavedFloat32(_ samples: [Float], channelCount: Int) -> [Float] {
        guard channelCount > 1 else { return samples }
        let frameCount = samples.count / channelCount
        guard frameCount > 0 else { return [] }

        var mono = [Float]()
        mono.reserveCapacity(frameCount)
        let invChannels = 1.0 / Float(channelCount)

        for frame in 0..<frameCount {
            let base = frame * channelCount
            var sum: Float = 0.0
            for ch in 0..<channelCount {
                sum += samples[base + ch]
            }
            mono.append(max(-1.0, min(1.0, sum * invChannels)))
        }
        return mono
    }

    /// Downmixes planar Float32 channel arrays to mono Float32.
    public static func downmixPlanarFloat32(_ channels: [[Float]]) -> [Float] {
        guard let first = channels.first else { return [] }
        if channels.count == 1 { return first }
        let frameCount = channels.map(\.count).min() ?? 0
        guard frameCount > 0 else { return [] }

        var mono = [Float](repeating: 0.0, count: frameCount)
        let invChannels = 1.0 / Float(channels.count)
        for ch in channels {
            for i in 0..<frameCount {
                mono[i] += ch[i] * invChannels
            }
        }
        for i in 0..<frameCount {
            mono[i] = max(-1.0, min(1.0, mono[i]))
        }
        return mono
    }

    // MARK: - Sample Rate Conversion

    /// Resamples mono Float32 audio from `fromSampleRate` to `toSampleRate`.
    ///
    /// Uses box-averaged anti-aliasing integration when downsampling (e.g. 48 kHz or 44.1 kHz -> 16 kHz)
    /// and linear interpolation when upsampling or near-1:1.
    public static func resampleMono(
        _ input: [Float],
        fromSampleRate: Double,
        toSampleRate: Double
    ) -> [Float] {
        guard !input.isEmpty, fromSampleRate > 0, toSampleRate > 0 else { return [] }
        if abs(fromSampleRate - toSampleRate) < 1.0 {
            return input
        }

        let ratio = fromSampleRate / toSampleRate
        let outputCount = max(1, Int((Double(input.count) / ratio).rounded(.down)))
        var output = [Float]()
        output.reserveCapacity(outputCount)

        if ratio > 1.05 {
            // Downsampling: integrate over the source window [srcStart, srcEnd] to reduce aliasing.
            for outIdx in 0..<outputCount {
                let srcStart = Double(outIdx) * ratio
                let srcEnd = min(Double(input.count), srcStart + ratio)
                let startIdx = Int(srcStart.rounded(.down))
                let endIdx = min(input.count - 1, Int(srcEnd.rounded(.up)) - 1)

                if startIdx >= endIdx {
                    output.append(input[min(startIdx, input.count - 1)])
                    continue
                }

                var weightedSum: Double = 0.0
                var totalWeight: Double = 0.0

                for i in startIdx...endIdx {
                    let segStart = max(srcStart, Double(i))
                    let segEnd = min(srcEnd, Double(i + 1))
                    let weight = max(0.0, segEnd - segStart)
                    if weight > 0 {
                        weightedSum += Double(input[i]) * weight
                        totalWeight += weight
                    }
                }
                output.append(totalWeight > 0 ? Float(weightedSum / totalWeight) : input[startIdx])
            }
        } else {
            // Upsampling or small rate adjustment: linear interpolation.
            for outIdx in 0..<outputCount {
                let srcPos = Double(outIdx) * ratio
                let i0 = min(input.count - 1, Int(srcPos.rounded(.down)))
                let i1 = min(input.count - 1, i0 + 1)
                let frac = Float(srcPos - Double(i0))
                let value = input[i0] * (1.0 - frac) + input[i1] * frac
                output.append(value)
            }
        }

        return output
    }

    /// One-shot conversion from interleaved Float32 (any sample rate / channel count) to
    /// MirrorBridge 16 kHz mono signed 16-bit LE PCM bytes.
    public static func convertInterleavedFloat32ToTargetPCM16LE(
        _ samples: [Float],
        sampleRate: Double,
        channelCount: Int,
        targetSampleRate: Double = Double(BridgeProtocolConstants.audioSampleRate)
    ) -> Data {
        let mono = downmixInterleavedFloat32(samples, channelCount: channelCount)
        let resampled = resampleMono(mono, fromSampleRate: sampleRate, toSampleRate: targetSampleRate)
        return float32ToPCM16LE(resampled)
    }

    /// Computes normalized RMS energy (`0.0 ... 1.0`) for UI audio level meters.
    public static func computeRMSLevel(_ samples: [Float]) -> Float {
        guard !samples.isEmpty else { return 0.0 }
        var sumSq: Double = 0.0
        for s in samples {
            let d = Double(s)
            sumSq += d * d
        }
        return Float(min(1.0, (sumSq / Double(samples.count)).squareRoot()))
    }

    // MARK: - Internal Raw Sample Reader

    @inline(__always)
    private static func readNormalizedSample(
        raw: UnsafeRawBufferPointer,
        offset: Int,
        format: SampleFormat
    ) -> Float {
        switch format {
        case let .int16(bigEndian):
            let b0 = UInt16(raw[offset])
            let b1 = UInt16(raw[offset + 1])
            let bits = bigEndian ? ((b0 << 8) | b1) : (b0 | (b1 << 8))
            let value = Int16(bitPattern: bits)
            return max(-1.0, min(1.0, Float(value) / 32768.0))

        case let .int32(bigEndian):
            let b0 = UInt32(raw[offset])
            let b1 = UInt32(raw[offset + 1])
            let b2 = UInt32(raw[offset + 2])
            let b3 = UInt32(raw[offset + 3])
            let bits = bigEndian
                ? ((b0 << 24) | (b1 << 16) | (b2 << 8) | b3)
                : (b0 | (b1 << 8) | (b2 << 16) | (b3 << 24))
            let value = Int32(bitPattern: bits)
            return max(-1.0, min(1.0, Float(Double(value) / 2147483648.0)))

        case let .float32(bigEndian):
            let b0 = UInt32(raw[offset])
            let b1 = UInt32(raw[offset + 1])
            let b2 = UInt32(raw[offset + 2])
            let b3 = UInt32(raw[offset + 3])
            let bits = bigEndian
                ? ((b0 << 24) | (b1 << 16) | (b2 << 8) | b3)
                : (b0 | (b1 << 8) | (b2 << 16) | (b3 << 24))
            let value = Float(bitPattern: bits)
            return value.isFinite ? max(-1.0, min(1.0, value)) : 0.0
        }
    }
}

// MARK: - Stateful Streaming Resampler & Packetizer

/// Stateful audio resampler + fixed-duration packetizer for real-time ReplayKit & AVAudioEngine streams.
///
/// Preserves fractional sample phase across consecutive callbacks and outputs uniform 20 ms (`640`-byte)
/// signed 16-bit LE PCM frames at 16,000 Hz mono.
public final class StreamingPcmResampler {
    public let targetSampleRate: Double
    public let frameSamples: Int

    private var sourceBuffer: [Float] = []
    private var fractionalCursor: Double = 0.0
    private var lastInputRate: Double = 0.0
    private var outputAccumulator: [Float] = []

    public init(
        targetSampleRate: Double = Double(BridgeProtocolConstants.audioSampleRate),
        frameSamples: Int = BridgeProtocolConstants.audioFrame20msSamples
    ) {
        self.targetSampleRate = targetSampleRate
        self.frameSamples = max(1, frameSamples)
    }

    public func reset() {
        sourceBuffer.removeAll(keepingCapacity: true)
        outputAccumulator.removeAll(keepingCapacity: true)
        fractionalCursor = 0.0
        lastInputRate = 0.0
    }

    /// Appends mono Float32 audio at `inputSampleRate` and returns zero or more complete
    /// `frameSamples * 2`-byte PCM16LE packets ready to transmit as `0x03` frames.
    public func append(monoSamples: [Float], inputSampleRate: Double) -> [Data] {
        guard !monoSamples.isEmpty, inputSampleRate > 0 else { return [] }

        if lastInputRate > 0 && abs(lastInputRate - inputSampleRate) > 1.0 {
            sourceBuffer.removeAll(keepingCapacity: true)
            fractionalCursor = 0.0
        }
        lastInputRate = inputSampleRate

        if abs(inputSampleRate - targetSampleRate) < 1.0 {
            outputAccumulator.append(contentsOf: monoSamples)
        } else {
            sourceBuffer.append(contentsOf: monoSamples)
            let ratio = inputSampleRate / targetSampleRate

            if ratio > 1.05 {
                while fractionalCursor + ratio <= Double(sourceBuffer.count) {
                    let srcStart = fractionalCursor
                    let srcEnd = fractionalCursor + ratio
                    let startIdx = Int(srcStart.rounded(.down))
                    let endIdx = min(sourceBuffer.count - 1, Int(srcEnd.rounded(.up)) - 1)

                    var weightedSum: Double = 0.0
                    var totalWeight: Double = 0.0
                    if startIdx <= endIdx {
                        for i in startIdx...endIdx {
                            let segStart = max(srcStart, Double(i))
                            let segEnd = min(srcEnd, Double(i + 1))
                            let weight = max(0.0, segEnd - segStart)
                            if weight > 0 {
                                weightedSum += Double(sourceBuffer[i]) * weight
                                totalWeight += weight
                            }
                        }
                    }
                    let sample = totalWeight > 0
                        ? Float(weightedSum / totalWeight)
                        : sourceBuffer[min(startIdx, sourceBuffer.count - 1)]
                    outputAccumulator.append(sample)
                    fractionalCursor += ratio
                }
            } else {
                while fractionalCursor + 1.0 < Double(sourceBuffer.count) {
                    let i0 = Int(fractionalCursor.rounded(.down))
                    let i1 = i0 + 1
                    let frac = Float(fractionalCursor - Double(i0))
                    let sample = sourceBuffer[i0] * (1.0 - frac) + sourceBuffer[i1] * frac
                    outputAccumulator.append(sample)
                    fractionalCursor += ratio
                }
            }

            let consumed = Int(fractionalCursor.rounded(.down))
            if consumed > 0 && consumed <= sourceBuffer.count {
                sourceBuffer.removeFirst(consumed)
                fractionalCursor -= Double(consumed)
            }
        }

        var packets = [Data]()
        while outputAccumulator.count >= frameSamples {
            let slice = Array(outputAccumulator[0..<frameSamples])
            outputAccumulator.removeFirst(frameSamples)
            packets.append(PcmAudioConverter.float32ToPCM16LE(slice))
        }
        return packets
    }

    /// Flushes any partially accumulated audio at the end of a stream, padded to a full frame if requested.
    public func flush(padToFrame: Bool = false) -> Data? {
        guard !outputAccumulator.isEmpty else { return nil }
        var remaining = outputAccumulator
        outputAccumulator.removeAll(keepingCapacity: true)
        if padToFrame && remaining.count < frameSamples {
            remaining.append(contentsOf: repeatElement(Float(0.0), count: frameSamples - remaining.count))
        }
        return PcmAudioConverter.float32ToPCM16LE(remaining)
    }
}
