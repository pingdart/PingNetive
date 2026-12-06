#if canImport(UIKit)
import UIKit

public final class PingNativeViewController: UIViewController {
    public let pingView = PingNativeView()

    public override func loadView() {
        view = pingView
        view.backgroundColor = .white
    }

    public override var preferredStatusBarStyle: UIStatusBarStyle {
        pingView.preferredStatusBarStyle
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        setNeedsStatusBarAppearanceUpdate()
    }
}

public final class PingNativeSceneDelegate: UIResponder, UIWindowSceneDelegate {
    public var window: UIWindow?

    public func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let win = UIWindow(windowScene: windowScene)
        win.rootViewController = PingNativeViewController()
        win.makeKeyAndVisible()
        self.window = win
    }

    public func sceneDidBecomeActive(_ scene: UIScene) {
        window?.rootViewController?.view.setNeedsDisplay()
    }
}

@main
final class PingNativeAppDelegate: UIResponder, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        true
    }

    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let cfg = UISceneConfiguration(
            name: "Default Configuration",
            sessionRole: connectingSceneSession.role
        )
        cfg.delegateClass = PingNativeSceneDelegate.self
        return cfg
    }
}
#endif
