// Makes Ladybird's window look like an app for Outlook: hides the address bar row, and the tab
// strip while there is only one tab. Ladybird has no such mode, so this is loaded into
// Ladybird's UI process with LD_PRELOAD by the outlook-ladybird launcher.
//
// It is linked without naming the Qt libraries: its Qt symbols bind to the Qt that Ladybird
// itself loads (the copy bundled with it), never to another Qt on the system. It takes itself
// out of LD_PRELOAD as it loads, so Ladybird's helper processes (which have no Qt) don't get it.
//
// Ladybird's widgets have no public API, so they are found by what they are:
//   - the tab strip: the widget named "LadybirdTabStrip";
//   - the address bar row: the Ladybird::WindowToolbar widget, and the stand-in of the same
//     height that keeps room for it at the top of the page.
// OUTLOOK_APPMODE_DUMP=1 prints the window's widget tree to stderr, to check these after a
// Ladybird update.

#include <QApplication>
#include <QCoreApplication>
#include <QEvent>
#include <QMainWindow>
#include <QTabBar>
#include <QWidget>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {

bool class_is(QObject const* object, char const* suffix)
{
    char const* name = object->metaObject()->className();
    size_t name_length = strlen(name), suffix_length = strlen(suffix);
    return name_length >= suffix_length && strcmp(name + name_length - suffix_length, suffix) == 0;
}

void dump(QWidget const* widget, int depth)
{
    auto geometry = widget->geometry();
    fprintf(stderr, "appmode: %*s%s \"%s\" %dx%d+%d+%d%s\n", depth * 2, "",
        widget->metaObject()->className(), widget->objectName().toUtf8().constData(),
        geometry.width(), geometry.height(), geometry.x(), geometry.y(),
        widget->isVisible() ? "" : " hidden");
    for (auto* child : widget->children()) {
        if (child->isWidgetType())
            dump(static_cast<QWidget const*>(child), depth + 1);
    }
}

void set_shown(QWidget* widget, bool shown)
{
    if (widget && widget->isVisibleTo(widget->parentWidget()) != shown)
        widget->setVisible(shown);
}

class AppMode final : public QObject {
public:
    bool event(QEvent* event) override
    {
        if (event->type() == QEvent::User) {
            startTimer(200);
            return true;
        }
        return QObject::event(event);
    }

protected:
    void timerEvent(QTimerEvent*) override
    {
        for (auto* window : QApplication::topLevelWidgets()) {
            if (window->isVisible() && window->inherits("QMainWindow"))
                apply(window);
        }
    }

private:
    void apply(QWidget* window)
    {
        auto* tab_strip = window->findChild<QWidget*>(QStringLiteral("LadybirdTabStrip"));
        auto* tab_bar = window->findChild<QTabBar*>();
        set_shown(tab_strip, tab_bar && tab_bar->count() > 1);

        for (auto* widget : window->findChildren<QWidget*>()) {
            if (!class_is(widget, "WindowToolbar"))
                continue;
            int height = widget->sizeHint().height();
            set_shown(widget, false);
            // The stand-in for the toolbar: a bare widget of its fixed height, first in its column.
            if (auto* column = widget->parentWidget()) {
                for (auto* sibling : column->findChildren<QWidget*>()) {
                    if (sibling->metaObject() == &QWidget::staticMetaObject && sibling->children().isEmpty()
                        && sibling->minimumHeight() == height && sibling->maximumHeight() == height)
                        set_shown(sibling, false);
                }
            }
        }

        if (m_dump && !m_dumped && window->isVisible()) {
            m_dumped = true;
            dump(window, 0);
        }
    }

    bool m_dump { getenv("OUTLOOK_APPMODE_DUMP") != nullptr };
    bool m_dumped { false };
};

void start()
{
    auto* app_mode = new AppMode;
    app_mode->setParent(QCoreApplication::instance());
    // The event loop may not run yet, so start the timer from it.
    QCoreApplication::postEvent(app_mode, new QEvent(QEvent::User));
}

__attribute__((constructor)) void leave_ld_preload()
{
    unsetenv("LD_PRELOAD");
}

}

Q_COREAPP_STARTUP_FUNCTION(start)
