package io.github.antoinecellerier.dmmtools;

import android.annotation.SuppressLint;
import android.content.res.Resources;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import android.widget.ToggleButton;

/**
 * Tells TalkBack what AccessKit's adapter leaves out. This stands before the
 * adapter's own delegate, adds to what it says and passes the rest on.
 *
 * The new state of a checkbox or button its user switches, which TalkBack was
 * silent on (AccessKit issue 861). TalkBack wants the state in words on the
 * control, and word that it changed. Android 11 brought both.
 *
 * That a page scrolled, on Android 8: the adapter's own word of it takes a
 * method Android 9 brought, and ended the application. The native side keeps
 * the scrolling from it there (scrolls.rs in crates/dmm-android).
 *
 * Each to go once the adapter does it.
 */
final class AdapterGaps extends View.AccessibilityDelegate {
    private static final int NONE = View.NO_ID;
    private static final boolean TELLS_STATES = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R;
    private static final boolean TELLS_SCROLLS = Build.VERSION.SDK_INT < Build.VERSION_CODES.P;

    private final View window;
    private final AccessibilityNodeProvider adapter;
    /** The control last pressed, if it can be on or off, and which it was. */
    private int pressed = NONE;
    private boolean wasOn;
    /** The page the screen reader last asked to scroll. */
    private int scrolled = NONE;

    private final AccessibilityNodeProvider provider = new AccessibilityNodeProvider() {
        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
            AccessibilityNodeInfo node = adapter.createAccessibilityNodeInfo(id);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
                    && node != null && node.isCheckable()) {
                node.setStateDescription(state(node));
            }
            return node;
        }

        @Override
        public AccessibilityNodeInfo findFocus(int focusType) {
            return adapter.findFocus(focusType);
        }

        @Override
        public boolean performAction(int id, int action, Bundle arguments) {
            if (action == AccessibilityNodeInfo.ACTION_CLICK) {
                AccessibilityNodeInfo node = adapter.createAccessibilityNodeInfo(id);
                boolean switches = node != null && node.isCheckable();
                pressed = switches ? id : NONE;
                wasOn = switches && node.isChecked();
            } else if (action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD
                    || action == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD) {
                scrolled = id;
            }
            return adapter.performAction(id, action, arguments);
        }
    };

    private AdapterGaps(View window, AccessibilityNodeProvider adapter) {
        this.window = window;
        this.adapter = adapter;
    }

    /**
     * On the view the adapter is on; null where it is not, and on a version
     * of Android with nothing to add.
     */
    // Public since Android 10, there before it: the adapter calls it too.
    @SuppressLint("NewApi")
    static AdapterGaps on(View window) {
        if (!TELLS_STATES && !TELLS_SCROLLS) {
            return null;
        }
        View.AccessibilityDelegate delegate = window.getAccessibilityDelegate();
        AccessibilityNodeProvider adapter =
                delegate == null ? null : delegate.getAccessibilityNodeProvider(window);
        if (adapter == null) {
            return null;
        }
        AdapterGaps gaps = new AdapterGaps(window, adapter);
        window.setAccessibilityDelegate(gaps);
        return gaps;
    }

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider(View host) {
        return provider;
    }

    /** Say the state of the control last pressed, once it changed. */
    void tellState() {
        if (!TELLS_STATES || pressed == NONE) {
            return;
        }
        AccessibilityNodeInfo node = adapter.createAccessibilityNodeInfo(pressed);
        if (node != null && node.isChecked() == wasOn) {
            // It was another control that changed.
            return;
        }
        if (node != null) {
            AccessibilityEvent event = event(
                    AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED, pressed, node);
            event.setContentChangeTypes(
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION);
            send(event);
        }
        pressed = NONE;
    }

    /**
     * Say that the page the screen reader asked to scroll is now at this
     * offset, of this many at most: it goes on to the next control only then.
     */
    void tellScrolled(int offset, int max) {
        if (!TELLS_SCROLLS || scrolled == NONE) {
            return;
        }
        AccessibilityNodeInfo node = adapter.createAccessibilityNodeInfo(scrolled);
        if (node == null) {
            scrolled = NONE;
            return;
        }
        AccessibilityEvent event = event(AccessibilityEvent.TYPE_VIEW_SCROLLED, scrolled, node);
        event.setScrollable(true);
        event.setScrollY(offset);
        event.setMaxScrollY(max);
        send(event);
    }

    // Its replacement came with Android 11.
    @SuppressWarnings("deprecation")
    private AccessibilityEvent event(int type, int id, AccessibilityNodeInfo node) {
        AccessibilityEvent event = AccessibilityEvent.obtain(type);
        event.setPackageName(window.getContext().getPackageName());
        event.setClassName(node.getClassName());
        event.setSource(window, id);
        return event;
    }

    private void send(AccessibilityEvent event) {
        AccessibilityManager manager =
                window.getContext().getSystemService(AccessibilityManager.class);
        // It throws where no accessibility service runs.
        if (window.getParent() != null && manager != null && manager.isEnabled()) {
            window.getParent().requestSendAccessibilityEvent(window, event);
        }
    }

    /**
     * The words the system's own checkboxes and buttons use, in its
     * translations; null, and TalkBack's own, where it has none by that name.
     */
    private CharSequence state(AccessibilityNodeInfo node) {
        boolean button = ToggleButton.class.getName().contentEquals(node.getClassName());
        String name = button
                ? (node.isChecked() ? "capital_on" : "capital_off")
                : (node.isChecked() ? "checked" : "not_checked");
        Resources resources = window.getResources();
        int id = resources.getIdentifier(name, "string", "android");
        return id == 0 ? null : resources.getText(id);
    }
}
