import Foundation
import Network
import Darwin
import MirrorBridgeCore

/// Represents a MirrorBridge desktop host discovered via mDNS/Bonjour (`_mirrorbridge._tcp`).
public struct DiscoveredHost: Identifiable, Hashable, Sendable {
    public let id: String
    public let serviceName: String
    public let displayName: String
    public let hostOS: String
    public let port: UInt16
    public let protocolVersion: String
    public var resolvedHost: String?
    public var isResolving: Bool

    public init(
        id: String,
        serviceName: String,
        displayName: String,
        hostOS: String,
        port: UInt16,
        protocolVersion: String,
        resolvedHost: String? = nil,
        isResolving: Bool = false
    ) {
        self.id = id
        self.serviceName = serviceName
        self.displayName = displayName
        self.hostOS = hostOS
        self.port = port
        self.protocolVersion = protocolVersion
        self.resolvedHost = resolvedHost
        self.isResolving = isResolving
    }

    /// Best-effort connectable host address (resolved IP when available, otherwise `<displayName>.local`).
    public var bestAddress: String {
        if let resolvedHost, !resolvedHost.isEmpty {
            return resolvedHost
        }
        let cleaned = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        if cleaned.contains(".") {
            return cleaned
        }
        return cleaned.isEmpty ? "" : "\(cleaned).local"
    }

    public var osDisplayLabel: String {
        switch hostOS.lowercased() {
        case "windows": return "Windows"
        case "macos", "darwin": return "macOS"
        case "linux": return "Linux"
        default: return hostOS.isEmpty ? "Desktop" : hostOS
        }
    }
}

/// Discovers MirrorBridge desktop hosts advertising `_mirrorbridge._tcp` using Apple `Network.framework`.
@MainActor
public final class DiscoveryService: ObservableObject {
    @Published public private(set) var hosts: [DiscoveredHost] = []
    @Published public private(set) var isScanning: Bool = false
    @Published public private(set) var statusMessage: String?

    private let networkQueue = DispatchQueue(label: "com.mirrorbridge.ios.bonjour", qos: .userInitiated)
    private let endpointStore = EndpointStore()

    public init() {}

    public func start() {
        stop()

        let parameters = NWParameters()
        parameters.includePeerToPeer = true

        let descriptor = NWBrowser.Descriptor.bonjourWithTXTRecord(
            type: BridgeProtocolConstants.bonjourServiceType,
            domain: nil
        )
        let newBrowser = NWBrowser(for: descriptor, using: parameters)
        endpointStore.setBrowser(newBrowser)

        newBrowser.stateUpdateHandler = { [weak self] state in
            Task { @MainActor [weak self] in
                guard let self else { return }
                switch state {
                case .ready:
                    self.isScanning = true
                    self.statusMessage = nil
                case let .waiting(error):
                    self.isScanning = false
                    self.statusMessage = Self.describeNetworkError(error)
                case let .failed(error):
                    self.isScanning = false
                    self.statusMessage = Self.describeNetworkError(error)
                case .cancelled:
                    self.isScanning = false
                default:
                    break
                }
            }
        }

        newBrowser.browseResultsChangedHandler = { [weak self] results, _ in
            guard let self else { return }
            var discovered: [DiscoveredHost] = []
            var activeIDs = Set<String>()

            for result in results {
                guard case let .service(name, type, domain, _) = result.endpoint else {
                    continue
                }
                let id = "\(name).\(type).\(domain)"
                activeIDs.insert(id)

                var txtDict: [String: String] = [:]
                if case let .bonjour(txtRecord) = result.metadata {
                    txtDict = txtRecord.dictionary
                }

                let displayName = (txtDict["host"]?.isEmpty == false ? txtDict["host"] : nil) ?? name
                let hostOS = txtDict["os"] ?? "desktop"
                let port = txtDict["port"].flatMap { UInt16($0) } ?? BridgeProtocolConstants.defaultPort
                let version = txtDict["v"] ?? "1"

                let existingIP = self.endpointStore.cachedHost(for: id)
                self.endpointStore.store(endpoint: result.endpoint, for: id)

                discovered.append(
                    DiscoveredHost(
                        id: id,
                        serviceName: name,
                        displayName: displayName,
                        hostOS: hostOS,
                        port: port,
                        protocolVersion: version,
                        resolvedHost: existingIP,
                        isResolving: existingIP == nil
                    )
                )

                if existingIP == nil {
                    self.resolveEndpoint(id: id, endpoint: result.endpoint)
                }
            }

            self.endpointStore.prune(keeping: activeIDs)
            let sorted = discovered.sorted { $0.displayName.localizedCaseInsensitiveCompare($1.displayName) == .orderedAscending }

            Task { @MainActor [weak self] in
                self?.hosts = sorted
            }
        }

        isScanning = true
        statusMessage = nil
        newBrowser.start(queue: networkQueue)
    }

    public func restart() {
        endpointStore.clearCache()
        start()
    }

    public func stop() {
        endpointStore.stopBrowser()
        endpointStore.cancelAllResolvers()
        isScanning = false
    }

    /// Resolves a Bonjour service endpoint to its concrete IPv4/IPv6 address if not yet resolved.
    public func resolveAddress(for host: DiscoveredHost) async -> (host: String, port: UInt16) {
        if let resolved = host.resolvedHost, !resolved.isEmpty {
            return (resolved, host.port)
        }
        guard let endpoint = endpointStore.endpoint(for: host.id) else {
            return (host.bestAddress, host.port)
        }

        let resolved: (String, UInt16)? = await withCheckedContinuation { continuation in
            let connection = NWConnection(to: endpoint, using: .tcp)
            let gate = OnceGate()

            let timeoutWork = DispatchWorkItem {
                if gate.tryEnter() {
                    connection.cancel()
                    continuation.resume(returning: nil)
                }
            }
            networkQueue.asyncAfter(deadline: .now() + 3.0, execute: timeoutWork)

            connection.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    timeoutWork.cancel()
                    var result: (String, UInt16)?
                    if case let .hostPort(nwHost, nwPort) = connection.currentPath?.remoteEndpoint,
                       let formatted = Self.formatHost(nwHost)
                    {
                        result = (formatted, nwPort.rawValue)
                    }
                    connection.cancel()
                    if gate.tryEnter() {
                        continuation.resume(returning: result)
                    }
                case .failed, .cancelled:
                    timeoutWork.cancel()
                    if gate.tryEnter() {
                        continuation.resume(returning: nil)
                    }
                default:
                    break
                }
            }
            connection.start(queue: networkQueue)
        }

        if let (ip, resolvedPort) = resolved {
            endpointStore.setCachedHost(ip, for: host.id)
            updateHostResolution(id: host.id, resolvedHost: ip, resolvedPort: resolvedPort)
            return (ip, resolvedPort)
        }

        return (host.bestAddress, host.port)
    }

    // MARK: - Private Resolution Helpers

    private nonisolated func resolveEndpoint(id: String, endpoint: NWEndpoint) {
        guard endpointStore.beginResolution(for: id) else { return }

        let connection = NWConnection(to: endpoint, using: .tcp)
        endpointStore.setResolver(connection, for: id)

        let timeout = DispatchWorkItem { [weak self] in
            connection.cancel()
            self?.endpointStore.finishResolution(for: id)
            Task { @MainActor [weak self] in
                self?.markResolutionFinished(id: id)
            }
        }
        networkQueue.asyncAfter(deadline: .now() + 4.0, execute: timeout)

        connection.stateUpdateHandler = { [weak self] state in
            guard let self else { return }
            switch state {
            case .ready:
                timeout.cancel()
                if case let .hostPort(nwHost, nwPort) = connection.currentPath?.remoteEndpoint,
                   let formatted = Self.formatHost(nwHost)
                {
                    self.endpointStore.setCachedHost(formatted, for: id)
                    let portValue = nwPort.rawValue
                    Task { @MainActor [weak self] in
                        self?.updateHostResolution(id: id, resolvedHost: formatted, resolvedPort: portValue)
                    }
                }
                connection.cancel()
                self.endpointStore.finishResolution(for: id)

            case .failed, .cancelled:
                timeout.cancel()
                self.endpointStore.finishResolution(for: id)
                Task { @MainActor [weak self] in
                    self?.markResolutionFinished(id: id)
                }

            default:
                break
            }
        }

        connection.start(queue: networkQueue)
    }

    private func updateHostResolution(id: String, resolvedHost: String, resolvedPort: UInt16) {
        guard let index = hosts.firstIndex(where: { $0.id == id }) else { return }
        let old = hosts[index]
        hosts[index] = DiscoveredHost(
            id: old.id,
            serviceName: old.serviceName,
            displayName: old.displayName,
            hostOS: old.hostOS,
            port: resolvedPort > 0 ? resolvedPort : old.port,
            protocolVersion: old.protocolVersion,
            resolvedHost: resolvedHost,
            isResolving: false
        )
    }

    private func markResolutionFinished(id: String) {
        guard let index = hosts.firstIndex(where: { $0.id == id }) else { return }
        hosts[index].isResolving = false
    }

    private nonisolated static func formatHost(_ host: NWEndpoint.Host) -> String? {
        switch host {
        case let .ipv4(ipv4):
            let bytes = ipv4.rawValue
            guard bytes.count == 4 else { return nil }
            let i0 = bytes.startIndex
            let i1 = bytes.index(after: i0)
            let i2 = bytes.index(after: i1)
            let i3 = bytes.index(after: i2)
            return "\(bytes[i0]).\(bytes[i1]).\(bytes[i2]).\(bytes[i3])"

        case let .ipv6(ipv6):
            let bytes = ipv6.rawValue
            guard bytes.count == 16 else { return nil }
            var addr = in6_addr()
            withUnsafeMutableBytes(of: &addr) { dst in
                bytes.withUnsafeBytes { src in
                    dst.copyMemory(from: src)
                }
            }
            var buffer = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
            guard inet_ntop(AF_INET6, &addr, &buffer, socklen_t(INET6_ADDRSTRLEN)) != nil else {
                return nil
            }
            return String(cString: buffer)

        case let .name(hostname, _):
            return hostname

        @unknown default:
            return nil
        }
    }

    private static func describeNetworkError(_ error: NWError) -> String {
        switch error {
        // -65570 == kDNSServiceErr_PolicyDenied in Apple's mDNSResponder dns_sd.h
        case let .dns(dnsErr) where dnsErr == -65570:
            return "Local Network access denied. Enable MirrorBridge in iOS Settings > Privacy & Security > Local Network."
        default:
            return "Bonjour discovery paused: \(error.localizedDescription)"
        }
    }
}

// MARK: - Thread-Safe Endpoint & Resolver Storage

private final class EndpointStore: @unchecked Sendable {
    private let lock = NSLock()
    private var browser: NWBrowser?
    private var endpoints: [String: NWEndpoint] = [:]
    private var cachedHosts: [String: String] = [:]
    private var activeResolvers: [String: NWConnection] = [:]
    private var inFlightIDs: Set<String> = []

    deinit {
        stopBrowser()
        cancelAllResolvers()
    }

    func setBrowser(_ newBrowser: NWBrowser) {
        lock.lock()
        let old = browser
        browser = newBrowser
        lock.unlock()
        old?.stateUpdateHandler = nil
        old?.browseResultsChangedHandler = nil
        old?.cancel()
    }

    func stopBrowser() {
        lock.lock()
        let old = browser
        browser = nil
        lock.unlock()
        old?.stateUpdateHandler = nil
        old?.browseResultsChangedHandler = nil
        old?.cancel()
    }

    func store(endpoint: NWEndpoint, for id: String) {
        lock.lock()
        endpoints[id] = endpoint
        lock.unlock()
    }

    func endpoint(for id: String) -> NWEndpoint? {
        lock.lock()
        defer { lock.unlock() }
        return endpoints[id]
    }

    func cachedHost(for id: String) -> String? {
        lock.lock()
        defer { lock.unlock() }
        return cachedHosts[id]
    }

    func setCachedHost(_ host: String, for id: String) {
        lock.lock()
        cachedHosts[id] = host
        lock.unlock()
    }

    func beginResolution(for id: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if inFlightIDs.contains(id) { return false }
        inFlightIDs.insert(id)
        return true
    }

    func setResolver(_ connection: NWConnection, for id: String) {
        lock.lock()
        activeResolvers[id]?.cancel()
        activeResolvers[id] = connection
        lock.unlock()
    }

    func finishResolution(for id: String) {
        lock.lock()
        activeResolvers.removeValue(forKey: id)
        inFlightIDs.remove(id)
        lock.unlock()
    }

    func prune(keeping activeIDs: Set<String>) {
        lock.lock()
        for key in endpoints.keys where !activeIDs.contains(key) {
            endpoints.removeValue(forKey: key)
            activeResolvers.removeValue(forKey: key)?.cancel()
            inFlightIDs.remove(key)
        }
        lock.unlock()
    }

    func clearCache() {
        lock.lock()
        cachedHosts.removeAll()
        lock.unlock()
    }

    func cancelAllResolvers() {
        lock.lock()
        let resolvers = Array(activeResolvers.values)
        activeResolvers.removeAll()
        inFlightIDs.removeAll()
        lock.unlock()
        resolvers.forEach { $0.cancel() }
    }
}

private final class OnceGate: @unchecked Sendable {
    private let lock = NSLock()
    private var entered = false

    func tryEnter() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if entered { return false }
        entered = true
        return true
    }
}
