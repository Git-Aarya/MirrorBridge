package com.mirrorbridge.android

import android.app.Application
import com.mirrorbridge.android.audio.BridgeAudioService
import com.mirrorbridge.android.ipc.LocalIpcServer
import com.mirrorbridge.android.network.BridgeClient
import com.mirrorbridge.android.protocol.MirrorProtocol

/**
 * Application-scoped container holding shared MirrorBridge networking & local IPC singletons
 * so [com.mirrorbridge.android.ui.MainActivity] and [BridgeAudioService] operate on the exact
 * same WebSocket session and loopback TCP IPC server (`127.0.0.1:7879`).
 */
class MirrorBridgeApp : Application() {

    lateinit var localIpcServer: LocalIpcServer
        private set

    lateinit var bridgeClient: BridgeClient
        private set

    override fun onCreate() {
        super.onCreate()
        localIpcServer = LocalIpcServer(MirrorProtocol.DEFAULT_IPC_PORT)
        localIpcServer.start()
        bridgeClient = BridgeClient(this, localIpcServer)
        BridgeAudioService.refreshInstalledExcludedApps(this)
    }

    override fun onTerminate() {
        bridgeClient.stopLanDiscovery()
        bridgeClient.disconnect()
        localIpcServer.shutdown()
        super.onTerminate()
    }
}
