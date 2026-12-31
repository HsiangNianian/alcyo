// Native StoreKit 2 bridge for Alcyo's one-time Full Unlock ("app.alcyo.board.unlock.full").
// Shared between macOS (13.0+) and iPadOS (17.0+).

import Foundation
import StoreKit

private let alcyoFullUnlockProductID = "app.alcyo.board.unlock.full"

public typealias AlcyoEntitlementCallback = @convention(c) (Bool, UnsafePointer<CChar>?) -> Void
public typealias AlcyoPurchaseCallback = @convention(c) (Int32, UnsafePointer<CChar>?) -> Void

private final class StoreKitBridgeState {
    static let shared = StoreKitBridgeState()
    let lock = NSLock()
    var listenerCallback: AlcyoEntitlementCallback?
    var updatesTask: Task<Void, Never>?

    private init() {}

    func replaceListener(callback: AlcyoEntitlementCallback, newTask: Task<Void, Never>) -> Task<Void, Never>? {
        lock.lock()
        let oldTask = updatesTask
        listenerCallback = callback
        updatesTask = newTask
        lock.unlock()
        return oldTask
    }

    func currentCallback() -> AlcyoEntitlementCallback? {
        lock.lock()
        let cb = listenerCallback
        lock.unlock()
        return cb
    }
}

private func notifyEntitlement(_ callback: AlcyoEntitlementCallback, unlocked: Bool, transactionID: String?) {
    if let tx = transactionID {
        tx.withCString { ptr in
            callback(unlocked, ptr)
        }
    } else {
        callback(unlocked, nil)
    }
}

private func notifyPurchase(_ callback: AlcyoPurchaseCallback, code: Int32, message: String?) {
    if let msg = message {
        msg.withCString { ptr in
            callback(code, ptr)
        }
    } else {
        callback(code, nil)
    }
}

@available(macOS 13.0, iOS 17.0, *)
private func queryCurrentEntitlement() async -> (Bool, String?) {
    for await verification in Transaction.currentEntitlements {
        guard case .verified(let transaction) = verification else { continue }
        if transaction.productID == alcyoFullUnlockProductID && transaction.revocationDate == nil {
            return (true, String(transaction.id))
        }
    }
    return (false, nil)
}

/// Returns true when StoreKit 2 can make payments on this OS version and device.
@_cdecl("alcyo_iap_available")
public func alcyo_iap_available() -> Bool {
    if #available(macOS 13.0, iOS 17.0, *) {
        return AppStore.canMakePayments
    }
    return false
}

/// Checks `Transaction.currentEntitlements` immediately and listens to `Transaction.updates`
/// for future purchases, restores, and refunds/revocations.
@_cdecl("alcyo_iap_start_listener")
public func alcyo_iap_start_listener(_ callback: AlcyoEntitlementCallback) {
    guard #available(macOS 13.0, iOS 17.0, *) else {
        return
    }
    let task = Task.detached(priority: .utility) {
        let initial = await queryCurrentEntitlement()
        if let cb = StoreKitBridgeState.shared.currentCallback() {
            notifyEntitlement(cb, unlocked: initial.0, transactionID: initial.1)
        }
        for await verification in Transaction.updates {
            if Task.isCancelled { break }
            guard case .verified(let transaction) = verification else { continue }
            guard transaction.productID == alcyoFullUnlockProductID else { continue }
            await transaction.finish()
            let updated = await queryCurrentEntitlement()
            if let cb = StoreKitBridgeState.shared.currentCallback() {
                notifyEntitlement(cb, unlocked: updated.0, transactionID: updated.1)
            }
        }
    }
    let old = StoreKitBridgeState.shared.replaceListener(callback: callback, newTask: task)
    old?.cancel()
}

/// Initiates the StoreKit 2 purchase flow for `app.alcyo.board.unlock.full`.
/// Callback code: 0 = purchased, 1 = cancelled, 2 = pending, -1 = error (+ message).
@_cdecl("alcyo_iap_purchase")
public func alcyo_iap_purchase(_ callback: AlcyoPurchaseCallback) {
    guard #available(macOS 13.0, iOS 17.0, *) else {
        notifyPurchase(callback, code: -1, message: "StoreKit 2 requires macOS 13+ or iOS 17+.")
        return
    }
    Task.detached(priority: .userInitiated) {
        do {
            let products = try await Product.products(for: [alcyoFullUnlockProductID])
            guard let product = products.first else {
                notifyPurchase(callback, code: -1, message: "Full Unlock is not yet available in the App Store.")
                return
            }
            let result = try await product.purchase()
            switch result {
            case .success(let verification):
                switch verification {
                case .verified(let transaction):
                    await transaction.finish()
                    notifyPurchase(callback, code: 0, message: String(transaction.id))
                case .unverified(_, let error):
                    notifyPurchase(callback, code: -1, message: error.localizedDescription)
                }
            case .userCancelled:
                notifyPurchase(callback, code: 1, message: nil)
            case .pending:
                notifyPurchase(callback, code: 2, message: nil)
            @unknown default:
                notifyPurchase(callback, code: -1, message: "Unexpected StoreKit purchase result.")
            }
        } catch {
            notifyPurchase(callback, code: -1, message: error.localizedDescription)
        }
    }
}

/// Syncs with the App Store and reports whether `app.alcyo.board.unlock.full` is entitled.
@_cdecl("alcyo_iap_restore")
public func alcyo_iap_restore(_ callback: AlcyoEntitlementCallback) {
    guard #available(macOS 13.0, iOS 17.0, *) else {
        notifyEntitlement(callback, unlocked: false, transactionID: nil)
        return
    }
    Task.detached(priority: .userInitiated) {
        do {
            try await AppStore.sync()
        } catch {
            // Fall through to checking currentEntitlements so offline/already-synced state still responds.
        }
        let state = await queryCurrentEntitlement()
        notifyEntitlement(callback, unlocked: state.0, transactionID: state.1)
    }
}
