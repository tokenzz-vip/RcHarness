import AVFoundation
import SiriRemoteSupport

typealias SiriRemoteAudioParser = SiriRemoteSupport.SiriRemoteAudioParser

/// The system Opus decoder maintains codec history between 20 ms packets.
@MainActor
final class SiriRemoteOpusDecoder {
    private let converter: AVAudioConverter
    private let input: AVAudioCompressedBuffer
    private let output: AVAudioPCMBuffer
    private var enhancer: RemoteVoiceEnhancer

    init?(gainDB: Float) {
        var stream = AudioStreamBasicDescription(mSampleRate: 16_000, mFormatID: kAudioFormatOpus,
            mFormatFlags: 0, mBytesPerPacket: 0, mFramesPerPacket: 320, mBytesPerFrame: 0,
            mChannelsPerFrame: 1, mBitsPerChannel: 0, mReserved: 0)
        guard let opus = AVAudioFormat(streamDescription: &stream),
              let pcm = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: false),
              let converter = AVAudioConverter(from: opus, to: pcm),
              let output = AVAudioPCMBuffer(pcmFormat: pcm, frameCapacity: 320) else { return nil }
        self.converter = converter
        self.input = AVAudioCompressedBuffer(format: opus, packetCapacity: 1, maximumPacketSize: 100)
        self.output = output
        enhancer = RemoteVoiceEnhancer(gainDB: gainDB)
    }

    func decode(_ frame: Data) -> [Int16]? {
        guard frame.first == 0xB8, frame.count <= input.maximumPacketSize else { return nil }
        input.packetCount = 1
        input.byteLength = UInt32(frame.count)
        input.packetDescriptions?.pointee = AudioStreamPacketDescription(mStartOffset: 0,
            mVariableFramesInPacket: 0, mDataByteSize: input.byteLength)
        frame.copyBytes(to: input.data.assumingMemoryBound(to: UInt8.self), count: frame.count)
        output.frameLength = 0
        var supplied = false
        let status = converter.convert(to: output, error: nil) { [input] _, state in
            guard !supplied else { state.pointee = .noDataNow; return nil }
            supplied = true
            state.pointee = .haveData
            return input
        }
        guard status != .error, output.frameLength > 0, let samples = output.int16ChannelData?[0] else { return nil }
        return enhancer.processInt16(Array(UnsafeBufferPointer(start: samples, count: Int(output.frameLength))))
    }
}
