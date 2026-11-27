// Overlays drawn over the windows on one output: drop previews, snap targets, the zoom
// rectangle, icon cards for windows too small to use, and tab strips. `overlays` is set by the
// effect; every item is {kind, x, y, w, h, title, icon, tabs: [{title, icon, selected}]}.
import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: root
    property var overlays: []

    Repeater {
        model: root.overlays

        delegate: Item {
            id: overlay
            required property var modelData
            x: modelData.x
            y: modelData.y
            width: modelData.w
            height: modelData.h

            // 0 drop slot, 1 tab target: where a dragged window would go.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 0 || overlay.modelData.kind === 1
                radius: Kirigami.Units.cornerRadius
                color: Qt.alpha(Kirigami.Theme.highlightColor, 0.15)
                border.color: Kirigami.Theme.highlightColor
                border.width: 2

                Kirigami.Icon {
                    anchors.centerIn: parent
                    visible: overlay.modelData.kind === 1
                    width: Kirigami.Units.iconSizes.huge
                    height: width
                    source: "tab-new"
                }
            }

            // 2 snap target: what releasing a camera gesture frames.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 2
                color: "transparent"
                radius: Kirigami.Units.cornerRadius
                border.color: Kirigami.Theme.highlightColor
                border.width: 3
            }

            // 3 the zoom rectangle being drawn.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 3
                color: Qt.alpha(Kirigami.Theme.highlightColor, 0.12)
                border.color: Kirigami.Theme.highlightColor
                border.width: 1
            }

            // 4 icon card: a window too small to use shows its app's colour and icon.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 4
                radius: Kirigami.Units.cornerRadius
                color: Qt.alpha(colors.average, 0.85)
                border.color: Qt.darker(colors.average, 1.4)
                border.width: 1

                Kirigami.ImageColors {
                    id: colors
                    source: overlay.modelData.icon ?? ""
                }

                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: Math.min(parent.width, parent.height, Kirigami.Units.iconSizes.huge) * 0.8
                    height: width
                    source: overlay.modelData.icon ?? ""
                }
            }

            // 6 group tile: a group too small to see, lined with its splits. Click to go in.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 6
                radius: Kirigami.Units.cornerRadius
                color: Qt.alpha(Kirigami.Theme.backgroundColor, 0.92)
                border.color: Kirigami.Theme.highlightColor
                border.width: 1

                Repeater {
                    model: overlay.modelData.kind === 6 ? overlay.modelData.parts : []

                    delegate: Rectangle {
                        required property var modelData
                        x: modelData.x
                        y: modelData.y
                        width: modelData.w
                        height: modelData.h
                        color: "transparent"
                        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.35)
                        border.width: 1
                    }
                }
            }

            // 5 tab strip at the top of a tab group's slot.
            Rectangle {
                anchors.fill: parent
                visible: overlay.modelData.kind === 5
                color: Kirigami.Theme.backgroundColor
                radius: Kirigami.Units.cornerRadius

                Row {
                    anchors.fill: parent

                    Repeater {
                        model: overlay.modelData.kind === 5 ? overlay.modelData.tabs : []

                        delegate: Rectangle {
                            required property var modelData
                            required property int index
                            width: parent.width / Math.max(1, overlay.modelData.tabs.length)
                            height: parent.height
                            color: modelData.selected ? Kirigami.Theme.highlightColor : "transparent"
                            radius: Kirigami.Units.cornerRadius

                            Row {
                                anchors.centerIn: parent
                                spacing: Kirigami.Units.smallSpacing
                                width: Math.min(implicitWidth, parent.width - Kirigami.Units.largeSpacing)

                                Kirigami.Icon {
                                    width: Kirigami.Units.iconSizes.small
                                    height: width
                                    anchors.verticalCenter: parent.verticalCenter
                                    source: modelData.icon ?? ""
                                }

                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: Math.min(implicitWidth, parent.parent.width - Kirigami.Units.iconSizes.small - 3 * Kirigami.Units.smallSpacing)
                                    elide: Text.ElideRight
                                    text: modelData.title ?? ""
                                    color: modelData.selected ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
