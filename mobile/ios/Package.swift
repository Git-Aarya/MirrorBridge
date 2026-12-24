// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "MirrorBridgeCore",
    platforms: [
        .iOS(.v16),
        .macOS(.v13),
    ],
    products: [
        .library(
            name: "MirrorBridgeCore",
            targets: ["MirrorBridgeCore"]
        ),
    ],
    targets: [
        .target(
            name: "MirrorBridgeCore",
            path: "Sources/MirrorBridgeCore"
        ),
        .testTarget(
            name: "MirrorBridgeCoreTests",
            dependencies: ["MirrorBridgeCore"],
            path: "Tests/MirrorBridgeCoreTests"
        ),
    ]
)
