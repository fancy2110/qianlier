//
//  NotificationDelegate.swift
//  iosApp
//
//  Created by fancy2110 on 2025/2/19.
//  Copyright © 2025 orgName. All rights reserved.
//
import UserNotifications



// 创建一个单独的委托类来处理通知事件
class NotificationDelegate:NSObject, UNUserNotificationCenterDelegate {
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification, withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        // 当应用在前台收到通知时调用
        completionHandler([.banner, .sound])
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler completionHandler: @escaping () -> Void) {
        // 当用户对通知进行操作时调用
        switch response.actionIdentifier {
        case UNNotificationDefaultActionIdentifier:
            print("用户点击了通知")
        default:
            break
        }
        completionHandler()
    }
}
