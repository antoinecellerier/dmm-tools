package io.github.antoinecellerier.dmmtools;

import android.app.AppOpsManager;
import android.app.NativeActivity;
import android.app.PendingIntent;
import android.app.PictureInPictureParams;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.content.res.XmlResourceParser;
import android.database.Cursor;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbManager;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.util.Log;
import android.util.Rational;
import android.view.Display;
import android.view.RoundedCorner;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import org.xmlpull.v1.XmlPullParser;
import org.xmlpull.v1.XmlPullParserException;

/** The activity the native library (crates/dmm-android) draws in. */
public class MainActivity extends NativeActivity {
    private static final int PICK_FILE = 1;
    /** Whether the system's bars are to stay hidden (setFullScreen). */
    private volatile boolean fullScreen;
    /** What the picker answered: the document, or this when none was picked. */
    private static final Uri NO_FILE = Uri.EMPTY;
    private final BlockingQueue<Uri> picked = new ArrayBlockingQueue<>(1);

    /** What openUsb answers in place of a descriptor (open_usb in crates/dmm-android). */
    private static final int USB_GONE = -1;
    private static final int USB_REFUSED = -2;
    private static final int USB_NOT_OPENED = -3;
    private static final String USB_PERMISSION =
            "io.github.antoinecellerier.dmmtools.USB_PERMISSION";
    /** How long the permission dialog may stay unanswered. */
    private static final long USB_ANSWER_SECONDS = 60;
    private final BlockingQueue<Boolean> usbAnswered = new ArrayBlockingQueue<>(1);
    /**
     * The devices not to ask the user about, by name, until they are
     * unplugged. One the user did not allow: a session that retries would
     * ask again every time. And one plugged in while the application runs:
     * the system asks about it itself, offering the application for it
     * (the manifest's USB_DEVICE_ATTACHED filter), and a request here would
     * put a second dialog over that one.
     */
    private final Set<String> usbNotAsked = ConcurrentHashMap.newKeySet();
    private BroadcastReceiver usbReceiver;
    /**
     * The devices plugged in while the application runs whose offer by the
     * system is not known to be answered.
     */
    private final Set<String> usbOfferPending = ConcurrentHashMap.newKeySet();
    /**
     * Set when the system's offer of a cable just plugged in was answered:
     * taken, which starts the activity for the cable, or turned down.
     */
    private final AtomicBoolean cableOffered = new AtomicBoolean();
    /** Whether openUsb waits for the answer to the permission dialog. */
    private volatile boolean usbAsking;
    /**
     * The shape the window floats in, as picture-in-picture, when the user
     * leaves; null when it is not to (keepOnTop). Only the UI thread's.
     */
    private Rational floatingShape;
    /**
     * Whether the document picker is up. Only the UI thread's.
     */
    private boolean picking;
    /** Whether the window floats, for the native side to draw for it. */
    private volatile boolean floating;
    /** The activity while its window floats. Only the UI thread's. */
    private static MainActivity afloat;
    /** Whether the activity is started: not hidden, nor the screen off. */
    private boolean started;
    /** Whether the native side was told it is resumed though it is paused. */
    private boolean drawsPaused;
    /** The ids of res/xml/usb_cables.xml as "vendor:product", once read. */
    private Set<String> offeredIds;

    /**
     * Shows the system's document picker and waits for the answer. Called by
     * the native side, on a thread of its own, for Import. Returns the path
     * of a copy of the document in the cache folder, as a document has no
     * path the native side could open, or null when none was picked.
     */
    public String pickFile() throws InterruptedException {
        picked.clear();
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                // A hint the picker may ignore: start where exports are
                // saved (android_save_folder in crates/dmm-gui/src/android.rs).
                intent.putExtra(
                        DocumentsContract.EXTRA_INITIAL_URI,
                        DocumentsContract.buildDocumentUri(
                                "com.android.externalstorage.documents",
                                "primary:Documents/dmm-tools"));
            }
            setPicking(true);
            try {
                startActivityForResult(intent, PICK_FILE);
            } catch (ActivityNotFoundException e) {
                setPicking(false);
                picked.offer(NO_FILE);
            }
        });
        Uri document = picked.take();
        if (document == NO_FILE) {
            return null;
        }
        try {
            return copyToCache(document).getPath();
        } catch (IOException e) {
            return null;
        }
    }

    /**
     * The system started the application for a cable (CableActivity and
     * PermissionActivity pass the intent on) while it was running: the
     * native side is told when it next asks. A cable that starts the
     * application needs no telling, as a start looks for one.
     */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (UsbManager.ACTION_USB_DEVICE_ATTACHED.equals(intent.getAction())) {
            takeCable();
        }
    }

    /**
     * The user gave the application a cable. The offer is over, which the
     * focus coming back may not say: a cable given for good shows no dialog.
     */
    private void takeCable() {
        usbOfferPending.clear();
        cableOffered.set(true);
        tellFloating();
    }

    /**
     * The system tells nobody that its offer of a cable was turned down.
     * Its dialog takes the focus, so a cable still not allowed when the
     * focus is back is one whose offer was: the native side is told, and
     * finds out why the cable does not open.
     */
    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus && fullScreen) {
            // A dialog or the keyboard may have brought the bars back.
            applyFullScreen();
        }
        UsbManager manager = (UsbManager) getSystemService(Context.USB_SERVICE);
        if (!hasFocus || manager == null) {
            return;
        }
        for (String name : usbOfferPending) {
            usbOfferPending.remove(name);
            UsbDevice device = manager.getDeviceList().get(name);
            if (device != null && !manager.hasPermission(device)) {
                cableOffered.set(true);
            }
        }
        tellFloating();
    }

    /**
     * Whether the system's offer of a cable was answered since this was
     * last asked: the cable is the application's to open, or the user
     * turned it down. Called by the native side's activity watcher
     * (watch_the_activity in crates/dmm-gui/src/android.rs), about once a second.
     */
    public boolean takeCableOffered() {
        return cableOffered.getAndSet(false);
    }

    /**
     * The USB devices attached, for the native side to find its cables
     * among: one line each, of the device's name, vendor id, product id and
     * product name, tab separated.
     */
    public String usbCables() {
        listenForUsb();
        UsbManager manager = (UsbManager) getSystemService(Context.USB_SERVICE);
        StringBuilder lines = new StringBuilder();
        if (manager == null) {
            return "";
        }
        for (UsbDevice device : manager.getDeviceList().values()) {
            String product = device.getProductName();
            lines.append(device.getDeviceName())
                    .append('\t').append(device.getVendorId())
                    .append('\t').append(device.getProductId())
                    .append('\t').append(product == null ? "" : product.replaceAll("[\t\n]", " "))
                    .append('\n');
        }
        return lines.toString();
    }

    /**
     * Opens the USB device of this name for the native side, asking the
     * user first where Android wants that, and waiting for the answer.
     * Called on the native side's acquisition thread. Returns a file
     * descriptor the caller owns, or a negative number: the device is gone,
     * was not allowed, or did not open.
     */
    public int openUsb(String name) throws InterruptedException {
        UsbManager manager = (UsbManager) getSystemService(Context.USB_SERVICE);
        UsbDevice device = manager == null ? null : manager.getDeviceList().get(name);
        if (device == null) {
            return USB_GONE;
        }
        if (!manager.hasPermission(device)) {
            if (usbNotAsked.contains(name)) {
                return USB_REFUSED;
            }
            usbAnswered.clear();
            listenForUsb();
            // An intent for this application alone, as a mutable one must
            // be; mutable for the system to add its answer.
            Intent answer = new Intent(USB_PERMISSION).setPackage(getPackageName());
            int flags = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
                    ? PendingIntent.FLAG_MUTABLE : 0;
            usbAsking = true;
            try {
                // Told before the dialog comes up, or the window floats under
                // it; not waited for long, if the UI thread is busy.
                CountDownLatch told = new CountDownLatch(1);
                runOnUiThread(() -> {
                    tellFloating();
                    told.countDown();
                });
                told.await(1, TimeUnit.SECONDS);
                manager.requestPermission(
                        device, PendingIntent.getBroadcast(this, 0, answer, flags));
                usbAnswered.poll(USB_ANSWER_SECONDS, TimeUnit.SECONDS);
            } finally {
                usbAsking = false;
                runOnUiThread(this::tellFloating);
            }
            if (!manager.hasPermission(device)) {
                usbNotAsked.add(name);
                return USB_REFUSED;
            }
        }
        UsbDeviceConnection connection = manager.openDevice(device);
        if (connection == null) {
            return USB_NOT_OPENED;
        }
        // A duplicate for the native side to own and close: the connection
        // would close the descriptor under it.
        try (ParcelFileDescriptor duplicate =
                ParcelFileDescriptor.fromFd(connection.getFileDescriptor())) {
            return duplicate.detachFd();
        } catch (IOException e) {
            return USB_NOT_OPENED;
        } finally {
            connection.close();
        }
    }

    /**
     * Registers, once, the receiver of the permission dialog's answer and
     * of devices coming and going. Called before the first listing, so a
     * device heard of here was plugged in after it.
     */
    private synchronized void listenForUsb() {
        if (usbReceiver != null) {
            return;
        }
        usbReceiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                String action = intent.getAction();
                if (UsbManager.ACTION_USB_DEVICE_ATTACHED.equals(action)
                        || UsbManager.ACTION_USB_DEVICE_DETACHED.equals(action)) {
                    UsbDevice device = intent.getParcelableExtra(UsbManager.EXTRA_DEVICE);
                    if (device == null) {
                        return;
                    }
                    if (UsbManager.ACTION_USB_DEVICE_ATTACHED.equals(action)) {
                        usbNotAsked.add(device.getDeviceName());
                        // The system offers the application for the devices
                        // the XML lists — its cables and meters: nothing is
                        // to be expected of a mouse.
                        if (isOffered(device)) {
                            usbOfferPending.add(device.getDeviceName());
                            tellFloating();
                        }
                    } else {
                        usbNotAsked.remove(device.getDeviceName());
                        usbOfferPending.remove(device.getDeviceName());
                        tellFloating();
                    }
                    return;
                }
                // What was answered is asked of the UsbManager.
                usbAnswered.offer(Boolean.TRUE);
            }
        };
        IntentFilter filter = new IntentFilter(USB_PERMISSION);
        filter.addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED);
        filter.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(usbReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            registerReceiver(usbReceiver, filter);
        }
    }

    /**
     * Hide the system's status and navigation bars, or show them again: the
     * native side's Full screen setting. A swipe from the screen's edge
     * shows hidden bars for a moment.
     */
    public void setFullScreen(boolean on) {
        fullScreen = on;
        runOnUiThread(this::applyFullScreen);
    }

    /**
     * Leave the application's window, as Home does, for a Back the native
     * side has nothing to close with: it floats if it is to, else goes to
     * the background. The system would do the latter itself for a launcher
     * activity; this one it would finish, and the session with it.
     */
    public void leave() {
        runOnUiThread(() -> {
            if (!enterFloating()) {
                moveTaskToBack(true);
            }
        });
    }

    /** Whether the system has a floating window to offer. */
    public boolean canFloat() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && getPackageManager().hasSystemFeature(
                        PackageManager.FEATURE_PICTURE_IN_PICTURE);
    }

    /**
     * Whether the user lets the application float. Android never asks: it
     * is so until turned off in its settings. Called only where canFloat
     * says it can, as is openFloatingSettings.
     */
    @SuppressWarnings("deprecation")
    public boolean mayFloat() {
        AppOpsManager ops = (AppOpsManager) getSystemService(Context.APP_OPS_SERVICE);
        String op = AppOpsManager.OPSTR_PICTURE_IN_PICTURE;
        int uid = Process.myUid();
        int mode = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q
                ? ops.unsafeCheckOpNoThrow(op, uid, getPackageName())
                : ops.checkOpNoThrow(op, uid, getPackageName());
        return mode == AppOpsManager.MODE_ALLOWED;
    }

    /** Open the system's page where the user lets the application float. */
    public void openFloatingSettings() {
        Uri self = Uri.fromParts("package", getPackageName(), null);
        runOnUiThread(() -> {
            try {
                // An action the SDK does not name.
                startActivity(new Intent("android.settings.PICTURE_IN_PICTURE_SETTINGS", self));
            } catch (ActivityNotFoundException | SecurityException e) {
                startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, self));
            }
        });
    }

    /**
     * Have the window float when the user leaves it, in the shape width to
     * height, or not, with a width of 0: the native side's Keep the reading
     * on top. Called only where canFloat says it can.
     */
    public void keepOnTop(int width, int height) {
        runOnUiThread(() -> {
            floatingShape = width > 0 ? new Rational(width, height) : null;
            tellFloating();
            if (floating) {
                // Android 12 gives a floating window its new shape only at
                // the next change to any window: lay this one out again.
                getWindow().setAttributes(getWindow().getAttributes());
            }
        });
    }

    private void setPicking(boolean on) {
        picking = on;
        tellFloating();
    }

    /**
     * Whether the system shows something of its own over the window, or is
     * about to: the document picker, or a dialog about a USB device. That is
     * no leaving the application, though the system takes it for that.
     */
    private boolean isAsked() {
        return picking || usbAsking || !usbOfferPending.isEmpty();
    }

    /** Tell the system how the window is to float, if it can. */
    private void tellFloating() {
        if (!canFloat()) {
            return;
        }
        try {
            setPictureInPictureParams(floatingParams());
        } catch (IllegalStateException e) {
            // The system throws at an activity on its way out, and from
            // Android 14 at more than 60 new shapes in a minute. The window
            // floats as it was last told.
            Log.w("dmm", "the window's floating stays as it was", e);
        }
    }

    /**
     * Hand a cable the user gave the application to the window that floats;
     * false when none does. What onNewIntent does for the whole window.
     */
    static boolean takeCableFloating() {
        if (afloat == null) {
            return false;
        }
        afloat.takeCable();
        return true;
    }

    /** Whether the window floats now, asked by the native side each frame. */
    public boolean isFloating() {
        return floating;
    }

    private PictureInPictureParams floatingParams() {
        PictureInPictureParams.Builder params = new PictureInPictureParams.Builder();
        if (floatingShape != null) {
            params.setAspectRatio(floatingShape);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The system floats it at a swipe home. What is drawn in the
            // small window is not the whole one shrunk: no seamless resize.
            params.setAutoEnterEnabled(floatingShape != null && !isAsked());
            params.setSeamlessResizeEnabled(false);
        }
        return params.build();
    }

    /**
     * Float now, if the window is to. False if not, or if the system does
     * not let it: the user can refuse it to an application.
     */
    private boolean enterFloating() {
        if (floatingShape == null) {
            return false;
        }
        try {
            return enterPictureInPictureMode(floatingParams());
        } catch (IllegalStateException e) {
            // Stopped since the native side asked: it is left already.
            return false;
        }
    }

    /**
     * Home, before Android 12, where the system does not float the window
     * by itself. Also called as the system shows something of its own over
     * the window (isAsked).
     */
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && Build.VERSION.SDK_INT < Build.VERSION_CODES.S
                && !isAsked()) {
            enterFloating();
        }
    }

    @Override
    public void onPictureInPictureModeChanged(boolean on, Configuration config) {
        super.onPictureInPictureModeChanged(on, config);
        floating = on;
        afloat = on ? this : null;
        if (on) {
            drawPaused();
        }
    }

    /**
     * Keep the native side drawing in the floating window. The system
     * pauses an activity there though it shows, and winit stops drawing and
     * resizing at a pause, which leaves a corner of the last whole window.
     * So it is told that it was resumed, by NativeActivity's own call.
     */
    private void drawPaused() {
        if (started) {
            super.onResume();
            drawsPaused = true;
        }
    }

    @Override
    protected void onStart() {
        super.onStart();
        started = true;
    }

    @Override
    protected void onResume() {
        super.onResume();
        drawsPaused = false;
    }

    /** Also when the screen comes back on over the floating window. */
    @Override
    protected void onPause() {
        super.onPause();
        if (isInPictureInPictureMode()) {
            drawPaused();
        }
    }

    @Override
    protected void onStop() {
        if (drawsPaused) {
            // The pause that drawPaused undid.
            drawsPaused = false;
            super.onPause();
        }
        started = false;
        super.onStop();
    }

    @SuppressWarnings("deprecation")
    private void applyFullScreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsetsController bars = getWindow().getInsetsController();
            if (bars == null) {
                return;
            }
            if (fullScreen) {
                bars.setSystemBarsBehavior(
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                bars.hide(WindowInsets.Type.systemBars());
            } else {
                bars.show(WindowInsets.Type.systemBars());
            }
        } else {
            // Before Android 11 the bars are the decor view's flags.
            getWindow().getDecorView().setSystemUiVisibility(fullScreen
                    ? View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                            | View.SYSTEM_UI_FLAG_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    : 0);
        }
    }

    /**
     * The radius of the screen's rounded corners in pixels, 0 for square
     * ones, for the native side to keep its drawing clear of them: full
     * screen, the window reaches into the corners.
     */
    public int screenCornerRadius() {
        int radius = 0;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            Display display = getDisplay();
            for (int position = 0; display != null && position < 4; position++) {
                RoundedCorner corner = display.getRoundedCorner(position);
                if (corner != null) {
                    radius = Math.max(radius, corner.getRadius());
                }
            }
        }
        if (radius == 0) {
            // Before Android 12, and where a device's corners are only in
            // its system resources.
            int id = getResources().getIdentifier("rounded_corner_radius", "dimen", "android");
            if (id != 0) {
                radius = getResources().getDimensionPixelSize(id);
            }
        }
        return radius;
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != PICK_FILE) {
            super.onActivityResult(requestCode, resultCode, data);
            return;
        }
        setPicking(false);
        Uri document = resultCode == RESULT_OK && data != null ? data.getData() : null;
        picked.offer(document != null ? document : NO_FILE);
    }

    /**
     * The languages the user wants the application in, most wanted first,
     * as comma-separated BCP 47 tags: the one picked for it in the system's
     * settings, where Android offers that, then the system's own.
     */
    public String appLanguages() {
        return getResources().getConfiguration().getLocales().toLanguageTags();
    }

    /**
     * Whether the device is one of those res/xml/usb_cables.xml lists —
     * the cables and the USBTMC meters the application opens, the ones the
     * system offers the application for when one is plugged in.
     */
    private synchronized boolean isOffered(UsbDevice device) {
        if (offeredIds == null) {
            Set<String> ids = new HashSet<>();
            try (XmlResourceParser xml = getResources().getXml(R.xml.usb_cables)) {
                for (int event = xml.next(); event != XmlPullParser.END_DOCUMENT; event = xml.next()) {
                    if (event == XmlPullParser.START_TAG && "usb-device".equals(xml.getName())) {
                        ids.add(xml.getAttributeValue(null, "vendor-id")
                                + ":" + xml.getAttributeValue(null, "product-id"));
                    }
                }
            } catch (XmlPullParserException | IOException e) {
                // Built into the package: it reads, or none is offered.
            }
            offeredIds = ids;
        }
        return offeredIds.contains(device.getVendorId() + ":" + device.getProductId());
    }

    /**
     * Copies a picked document into the cache folder, under its own name,
     * in place of the one copied before: one import is open at a time.
     */
    private File copyToCache(Uri document) throws IOException {
        String name = "import";
        try (Cursor cursor = getContentResolver().query(
                document, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) {
                // The last path segment only: the name is the provider's.
                name = new File(cursor.getString(0)).getName();
            }
        }
        File dir = new File(getCacheDir(), "import");
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("cannot create " + dir);
        }
        File[] earlier = dir.listFiles();
        if (earlier != null) {
            for (File file : earlier) {
                file.delete();
            }
        }
        File copy = new File(dir, name);
        try (InputStream in = getContentResolver().openInputStream(document);
                OutputStream out = new FileOutputStream(copy)) {
            if (in == null) {
                throw new IOException("cannot open " + document);
            }
            byte[] buffer = new byte[65536];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
            }
        }
        return copy;
    }

    /**
     * Ends the process with the activity. The native event loop does not
     * end when the activity is destroyed, the destroy callback waits for it,
     * and it can be built only once per process: left alive, closing would
     * hang and the next launch could not start.
     */
    @Override
    protected void onDestroy() {
        if (afloat == this) {
            afloat = null;
        }
        if (isFinishing()) {
            System.exit(0);
        }
        super.onDestroy();
    }
}
