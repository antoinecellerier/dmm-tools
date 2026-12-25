package io.github.antoinecellerier.dmmtools;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothSocket;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.location.LocationManager;
import android.os.Build;
import android.os.ParcelUuid;
import android.provider.Settings;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

/**
 * Classic Bluetooth SPP/RFCOMM for the native SPP transport: paired classic
 * discovery through Java's Bluetooth APIs, insecure SPP sockets and the byte
 * streams on them. MainActivity's public methods delegate here; all calls
 * arrive on native threads.
 */
final class SppBridge {
    private static final UUID SPP_UUID =
            UUID.fromString("00001101-0000-1000-8000-00805f9b34fb");
    /** Bound on unread bytes held for a link; the reader blocks while full. */
    private static final int MAX_PENDING_BYTES = 65536;

    private final Context context;
    private final Object lock = new Object();
    /** Bonded and heard peers of this scan, by address. */
    private final Map<String, Peer> peers = new LinkedHashMap<>();
    private final Map<Long, Link> links = new LinkedHashMap<>();
    private long nextHandle = 1;
    private BroadcastReceiver receiver;
    private boolean scanning;
    private boolean discoveryActive;

    SppBridge(Context context) {
        this.context = context.getApplicationContext();
    }

    String preflight() {
        try {
            if (!context.getPackageManager()
                    .hasSystemFeature(PackageManager.FEATURE_BLUETOOTH)) {
                return "no_adapter";
            }
            BluetoothAdapter adapter = adapter();
            if (adapter == null) {
                return "no_adapter";
            }
            if (!adapter.isEnabled()) {
                return "powered_off";
            }
            return "ok";
        } catch (Exception e) {
            return error(e);
        }
    }

    String scanStart() {
        String pre = preflight();
        if (!"ok".equals(pre)) {
            return pre;
        }
        try {
            BluetoothAdapter adapter = adapter();
            List<BluetoothDevice> bonded = new ArrayList<>(adapter.getBondedDevices());
            synchronized (lock) {
                peers.clear();
            }
            for (BluetoothDevice device : bonded) {
                remember(device, false);
            }
            if (locationOff()) {
                return "location_off";
            }
            releaseReceiver();
            ensureReceiver();
            if (scanning) {
                try {
                    adapter.cancelDiscovery();
                } catch (Exception ignored) {
                    // A discovery that is already stopping is fine.
                }
                scanning = false;
                waitDiscoveryIdle(1000);
            }
            if (!startDiscovery(adapter)) {
                releaseReceiver();
                return error("could not start Bluetooth discovery");
            }
            scanning = true;
            return "ok";
        } catch (Exception e) {
            releaseReceiver();
            return error(e);
        }
    }

    private boolean startDiscovery(BluetoothAdapter adapter) throws InterruptedException {
        long deadline = System.nanoTime() + 1_500_000_000L;
        while (true) {
            synchronized (lock) {
                discoveryActive = true;
            }
            if (adapter.startDiscovery()) {
                return true;
            }
            synchronized (lock) {
                discoveryActive = false;
                lock.notifyAll();
                long remaining = deadline - System.nanoTime();
                if (remaining > 0) {
                    lock.wait(Math.max(1, Math.min(remaining / 1_000_000L, 100L)));
                }
            }
            if (System.nanoTime() >= deadline) {
                return false;
            }
        }
    }

    private void waitDiscoveryIdle(long timeoutMs) {
        long deadline = System.nanoTime() + timeoutMs * 1_000_000L;
        synchronized (lock) {
            while (discoveryActive) {
                long remaining = deadline - System.nanoTime();
                if (remaining <= 0) {
                    discoveryActive = false;
                    lock.notifyAll();
                    return;
                }
                try {
                    lock.wait(Math.max(1, Math.min(remaining / 1_000_000L, 100L)));
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    discoveryActive = false;
                    lock.notifyAll();
                    return;
                }
            }
        }
    }

    String scanPeers() {
        StringBuilder out = new StringBuilder();
        synchronized (lock) {
            for (Peer peer : peers.values()) {
                out.append(peer.address).append('\t');
                if (peer.name != null) {
                    out.append(peer.name);
                }
                out.append('\t').append(peer.heard ? '1' : '0').append('\n');
            }
        }
        return out.toString();
    }

    void scanStop() {
        try {
            if (scanning) {
                BluetoothAdapter adapter = adapter();
                if (adapter != null) {
                    adapter.cancelDiscovery();
                }
                scanning = false;
                waitDiscoveryIdle(1000);
            }
        } catch (Exception ignored) {
            // Stopping a scan that the system already stopped is harmless.
        }
        releaseReceiver();
    }

    String nameAt(String address) {
        String normalized = normalizeAddress(address);
        if (normalized == null) {
            return "";
        }
        synchronized (lock) {
            Peer known = peers.get(normalized);
            if (known != null && known.name != null) {
                return known.name;
            }
        }
        try {
            BluetoothDevice device = adapter().getRemoteDevice(normalized);
            String name = nameOf(device);
            if (name != null) {
                synchronized (lock) {
                    Peer known = peers.get(normalized);
                    if (known != null && known.name == null) {
                        known.name = name;
                    }
                }
                return name;
            }
        } catch (Exception ignored) {
            // Unknown or unreadable name: the address alone is enough.
        }
        return "";
    }

    boolean advertisesSpp(String address) {
        String normalized = normalizeAddress(address);
        if (normalized == null) {
            return false;
        }
        try {
            BluetoothAdapter adapter = adapter();
            if (adapter == null) {
                return false;
            }
            BluetoothDevice device = adapter.getRemoteDevice(normalized);
            ParcelUuid[] uuids = device.getUuids();
            if (uuids == null) {
                return false;
            }
            for (ParcelUuid uuid : uuids) {
                if (SPP_UUID.equals(uuid.getUuid())) {
                    return true;
                }
            }
        } catch (Exception ignored) {
            // No cached SDP record is not a claim that SPP is absent.
        }
        return false;
    }

    String openStart(String address) {
        String normalized = normalizeAddress(address);
        if (normalized == null) {
            return error("invalid Bluetooth address");
        }
        try {
            BluetoothAdapter adapter = adapter();
            if (adapter == null) {
                return "no_adapter";
            }
            if (!adapter.isEnabled()) {
                return "powered_off";
            }
            BluetoothDevice device = adapter.getRemoteDevice(normalized);
            BluetoothSocket socket = device.createInsecureRfcommSocketToServiceRecord(SPP_UUID);
            Link link;
            synchronized (lock) {
                long id = nextHandle++;
                if (nextHandle <= 0) {
                    nextHandle = 1;
                }
                link = new Link(id, socket);
                links.put(id, link);
            }
            Thread connect = new Thread(() -> connect(link, adapter), "dmm-spp-connect-" + link.id);
            connect.setDaemon(true);
            link.connectThread = connect;
            connect.start();
            return "ok\t" + link.id;
        } catch (Exception e) {
            return error(e);
        }
    }

    String openState(long handle) {
        Link link;
        synchronized (lock) {
            link = links.get(handle);
        }
        if (link == null) {
            return "failed\tlink closed";
        }
        if (link.state == Link.CONNECTING) {
            return "connecting";
        }
        if (link.state == Link.CONNECTED) {
            return "connected";
        }
        String why = link.failure;
        return "failed\t" + (why == null ? "connection failed" : why);
    }

    byte[] read(long handle, int timeoutMs, int maxBytes) {
        Link link;
        synchronized (lock) {
            link = links.get(handle);
        }
        if (link == null) {
            return null;
        }
        return link.read(timeoutMs, maxBytes);
    }

    String write(long handle, byte[] data, int timeoutMs) {
        Link link;
        synchronized (lock) {
            link = links.get(handle);
        }
        if (link == null) {
            return "link closed";
        }
        return link.write(data, timeoutMs);
    }

    void close(long handle) {
        Link link;
        synchronized (lock) {
            link = links.remove(handle);
        }
        if (link != null) {
            link.close();
        }
    }

    private void connect(Link link, BluetoothAdapter adapter) {
        try {
            try {
                adapter.cancelDiscovery();
            } catch (Exception ignored) {
                // Discovery may be owned by another app; connect still tries.
            }
            if (link.isClosed()) {
                link.failConnect("link closed");
                return;
            }
            link.socket.connect();
            link.startIo();
        } catch (Exception e) {
            link.failConnect(describe(e));
        }
    }

    private BluetoothAdapter adapter() {
        BluetoothManager manager =
                (BluetoothManager) context.getSystemService(Context.BLUETOOTH_SERVICE);
        return manager == null ? null : manager.getAdapter();
    }

    private static String normalizeAddress(String address) {
        if (address == null || !BluetoothAdapter.checkBluetoothAddress(address)) {
            return null;
        }
        return address.toUpperCase(Locale.ROOT);
    }

    private boolean locationOff() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            return false;
        }
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                LocationManager manager =
                        (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
                return manager != null && !manager.isLocationEnabled();
            }
            int mode = Settings.Secure.getInt(
                    context.getContentResolver(),
                    Settings.Secure.LOCATION_MODE,
                    Settings.Secure.LOCATION_MODE_OFF);
            return mode == Settings.Secure.LOCATION_MODE_OFF;
        } catch (Exception e) {
            return false;
        }
    }

    private void ensureReceiver() {
        if (receiver != null) {
            return;
        }
        receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context ignored, Intent intent) {
                String action = intent == null ? null : intent.getAction();
                if (BluetoothAdapter.ACTION_DISCOVERY_FINISHED.equals(action)) {
                    synchronized (lock) {
                        discoveryActive = false;
                        lock.notifyAll();
                    }
                    return;
                }
                BluetoothDevice device = deviceFrom(intent);
                if (device != null) {
                    remember(device, true);
                }
            }
        };
        IntentFilter filter = new IntentFilter(BluetoothDevice.ACTION_FOUND);
        filter.addAction(BluetoothAdapter.ACTION_DISCOVERY_FINISHED);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // The Bluetooth process is privileged but not the system UID, so
            // a not-exported receiver would not hear its discovery broadcasts.
            context.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED);
        } else {
            context.registerReceiver(receiver, filter);
        }
    }

    private void releaseReceiver() {
        if (receiver == null) {
            return;
        }
        try {
            context.unregisterReceiver(receiver);
        } catch (Exception ignored) {
            // Already unregistered by the system.
        }
        receiver = null;
    }

    @SuppressWarnings("deprecation")
    private static BluetoothDevice deviceFrom(Intent intent) {
        if (intent == null) {
            return null;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE, BluetoothDevice.class);
        }
        return intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
    }

    private void remember(BluetoothDevice device, boolean heard) {
        String address;
        try {
            address = normalizeAddress(device.getAddress());
        } catch (Exception e) {
            return;
        }
        if (address == null) {
            return;
        }
        synchronized (lock) {
            Peer peer = peers.get(address);
            if (peer == null) {
                peer = new Peer(address);
                peer.name = nameOf(device);
                peer.heard = heard;
                peers.put(address, peer);
            } else {
                if (peer.name == null) {
                    peer.name = nameOf(device);
                }
                if (heard) {
                    peer.heard = true;
                }
            }
        }
    }

    private static String nameOf(BluetoothDevice device) {
        try {
            String name = device.getName();
            if (name == null || name.trim().isEmpty()) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    name = device.getAlias();
                }
            }
            if (name == null) {
                return null;
            }
            name = name.trim().replace('\t', ' ').replace('\n', ' ').replace('\r', ' ');
            return name.isEmpty() ? null : name;
        } catch (Exception e) {
            return null;
        }
    }

    private static String error(Throwable e) {
        return "error\t" + describe(e);
    }

    private static String error(String message) {
        return "error\t" + message;
    }

    private static String describe(Throwable e) {
        String message = e.getMessage();
        if (message != null && !message.isEmpty()) {
            return message;
        }
        return e.getClass().getSimpleName();
    }

    private static final class Peer {
        final String address;
        String name;
        boolean heard;

        Peer(String address) {
            this.address = address;
        }
    }

    /** One RFCOMM socket and the threads that drive its streams. */
    private static final class Link {
        static final int CONNECTING = 0;
        static final int CONNECTED = 1;
        static final int FAILED = 2;

        final long id;
        final BluetoothSocket socket;
        volatile int state = CONNECTING;
        volatile String failure;
        Thread connectThread;
        Thread readerThread;
        Thread writerThread;
        private InputStream input;
        private OutputStream output;
        private boolean closed;
        private final ArrayDeque<Chunk> chunks = new ArrayDeque<>();
        private int pendingBytes;
        private final BlockingQueue<WriteTask> writes = new LinkedBlockingQueue<>();

        Link(long id, BluetoothSocket socket) {
            this.id = id;
            this.socket = socket;
        }

        synchronized boolean isClosed() {
            return closed;
        }

        void startIo() throws Exception {
            synchronized (this) {
                if (closed) {
                    throw new Exception("link closed");
                }
            }
            input = socket.getInputStream();
            output = socket.getOutputStream();
            readerThread = new Thread(this::readLoop, "dmm-spp-read-" + id);
            writerThread = new Thread(this::writeLoop, "dmm-spp-write-" + id);
            readerThread.setDaemon(true);
            writerThread.setDaemon(true);
            readerThread.start();
            writerThread.start();
            synchronized (this) {
                if (!closed) {
                    state = CONNECTED;
                }
            }
        }

        void failConnect(String why) {
            failure = why;
            state = FAILED;
            fail(why);
        }

        void close() {
            fail("link closed");
            Thread connect = connectThread;
            if (connect != null && connect != Thread.currentThread()) {
                connect.interrupt();
            }
        }

        private void fail(String why) {
            synchronized (this) {
                if (closed) {
                    return;
                }
                closed = true;
                if (failure == null) {
                    failure = why;
                }
                notifyAll();
            }
            try {
                socket.close();
            } catch (Exception ignored) {
                // The socket is closed or already gone.
            }
            Thread connect = connectThread;
            if (connect != null && connect != Thread.currentThread()) {
                connect.interrupt();
            }
            Thread reader = readerThread;
            if (reader != null && reader != Thread.currentThread()) {
                reader.interrupt();
            }
            Thread writer = writerThread;
            if (writer != null && writer != Thread.currentThread()) {
                writer.interrupt();
            }
            failPendingWrites(why);
        }

        private void failPendingWrites(String why) {
            List<WriteTask> pending = new ArrayList<>();
            writes.drainTo(pending);
            for (WriteTask task : pending) {
                task.complete(why);
            }
        }

        private void readLoop() {
            try {
                byte[] buffer = new byte[4096];
                while (!isClosed()) {
                    int n = input.read(buffer);
                    if (n < 0) {
                        fail("link closed");
                        return;
                    }
                    if (n > 0) {
                        offer(Arrays.copyOf(buffer, n));
                    }
                }
            } catch (Exception e) {
                fail(describe(e));
            }
        }

        private void writeLoop() {
            try {
                while (true) {
                    WriteTask task = writes.take();
                    if (isClosed()) {
                        task.complete("link closed");
                        continue;
                    }
                    try {
                        output.write(task.data);
                        output.flush();
                        task.complete(null);
                    } catch (Exception e) {
                        String why = describe(e);
                        task.complete(why);
                        fail(why);
                        return;
                    }
                }
            } catch (InterruptedException e) {
                failPendingWrites("link closed");
            }
        }

        private synchronized void offer(byte[] data) throws InterruptedException {
            while (!closed && pendingBytes + data.length > MAX_PENDING_BYTES) {
                wait();
            }
            if (closed) {
                return;
            }
            chunks.add(new Chunk(data));
            pendingBytes += data.length;
            notifyAll();
        }

        byte[] read(int timeoutMs, int maxBytes) {
            if (maxBytes <= 0) {
                return new byte[0];
            }
            long timeoutNanos = Math.max(0, timeoutMs) * 1_000_000L;
            long deadline = System.nanoTime() + timeoutNanos;
            synchronized (this) {
                while (chunks.isEmpty()) {
                    if (closed) {
                        return null;
                    }
                    long remaining = deadline - System.nanoTime();
                    if (remaining <= 0) {
                        return new byte[0];
                    }
                    long millis = remaining / 1_000_000L;
                    int nanos = (int) (remaining % 1_000_000L);
                    try {
                        wait(millis, nanos);
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                        return null;
                    }
                }
                int n = Math.min(maxBytes, pendingBytes);
                byte[] out = new byte[n];
                int copied = 0;
                while (copied < n) {
                    Chunk chunk = chunks.peek();
                    int take = Math.min(n - copied, chunk.data.length - chunk.offset);
                    System.arraycopy(chunk.data, chunk.offset, out, copied, take);
                    chunk.offset += take;
                    copied += take;
                    if (chunk.offset == chunk.data.length) {
                        chunks.poll();
                    }
                }
                pendingBytes -= n;
                notifyAll();
                return out;
            }
        }

        String write(byte[] data, int timeoutMs) {
            if (data == null) {
                data = new byte[0];
            }
            if (isClosed()) {
                return "link closed";
            }
            WriteTask task = new WriteTask(data);
            writes.offer(task);
            if (isClosed()) {
                writes.remove(task);
                task.complete("link closed");
            }
            try {
                if (!task.done.await(Math.max(0, timeoutMs), TimeUnit.MILLISECONDS)) {
                    fail("write timed out");
                    return "write timed out";
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                fail("write interrupted");
                return "write interrupted";
            }
            return task.error;
        }

        private static String describe(Throwable e) {
            String message = e.getMessage();
            if (message != null && !message.isEmpty()) {
                return message;
            }
            return e.getClass().getSimpleName();
        }
    }

    private static final class Chunk {
        final byte[] data;
        int offset;

        Chunk(byte[] data) {
            this.data = data;
        }
    }

    private static final class WriteTask {
        final byte[] data;
        final CountDownLatch done = new CountDownLatch(1);
        volatile String error;

        WriteTask(byte[] data) {
            this.data = data;
        }

        void complete(String error) {
            this.error = error;
            done.countDown();
        }
    }
}
