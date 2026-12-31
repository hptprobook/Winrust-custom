import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.plasma5support as Plasma5Support

Kirigami.FormLayout {
    id: root
    property alias formLayout: root
    property var configDialog
    property var wallpaperConfiguration
    signal configurationChanged()
    twinFormLayouts: parentLayout

    readonly property string desktopId: "io.github.frame_rust.Manager.desktop"

    Plasma5Support.DataSource {
        id: apps
    }

    QQC2.Button {
        id: launch
        icon.name: "io.github.frame_rust.Manager"
        icon.source: StandardPaths.locate(StandardPaths.GenericDataLocation,
                                          "icons/hicolor/256x256/apps/io.github.frame_rust.Manager.png")
        icon.color: "transparent"
        text: qsTr("Open Frame")
        enabled: StandardPaths.locate(StandardPaths.ApplicationsLocation, root.desktopId).toString().length > 0
        onClicked: {
            // Defer loading the application menu until the first launch.
            apps.engine = "apps"
            const service = apps.serviceForSource(root.desktopId)
            if (service)
                service.startOperationCall(service.operationDescription("launch"))
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        text: launch.enabled
            ? qsTr("Apply these settings, then choose a wallpaper in Frame.")
            : qsTr("Install the Frame application to open it from here.")
    }
}
