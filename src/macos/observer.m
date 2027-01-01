// A serial CoreBluetooth delegate. No pairing, connections, GATT or login integration.
#import <CoreBluetooth/CoreBluetooth.h>
#import <Foundation/Foundation.h>
#import <mach/mach_time.h>
#import <string.h>

typedef struct {
    uint64_t at_ns;
    uint8_t identifier[16];
    int16_t dbm;
    char label[96];
} PertoPacket;
_Static_assert(sizeof(PertoPacket) == 128, "Packet ABI mismatch");

uint64_t perto_clock_ns(void) {
    mach_timebase_info_data_t scale;
    if (mach_timebase_info(&scale) != KERN_SUCCESS || !scale.denom) return 0;
    return (uint64_t)((__uint128_t)mach_continuous_time() * scale.numer / scale.denom);
}

enum { PertoPermission = -1, PertoRadio = -2, PertoRead = -3, PertoCapacity = 512 };

@interface PertoObserver : NSObject <CBCentralManagerDelegate> {
@public
    dispatch_queue_t queue;
    CBCentralManager *manager;
    PertoPacket packets[PertoCapacity];
    int count;
    int failure;
    BOOL started;
}
@end

@implementation PertoObserver
- (void)centralManagerDidUpdateState:(CBCentralManager *)central {
    switch (central.state) {
        case CBManagerStatePoweredOn:
            if (failure == 0 && !started) {
                [central scanForPeripheralsWithServices:nil
                    options:@{CBCentralManagerScanOptionAllowDuplicatesKey: @YES}];
                started = YES;
            }
            break;
        case CBManagerStateUnauthorized: failure = PertoPermission; break;
        case CBManagerStatePoweredOff:
        case CBManagerStateUnsupported: failure = PertoRadio; break;
        case CBManagerStateUnknown:
            if (started) failure = PertoRead;
            break;
        default: failure = PertoRead; break;
    }
}

- (void)centralManager:(CBCentralManager *)central
 didDiscoverPeripheral:(CBPeripheral *)peripheral
     advertisementData:(NSDictionary<NSString *, id> *)data
                  RSSI:(NSNumber *)rssi {
    if (central != manager || failure || !started || !rssi || !peripheral.identifier) return;
    if (rssi.integerValue < -127 || rssi.integerValue > 20) return;
    if (count >= PertoCapacity) {
        failure = PertoRead;
        return;
    }
    PertoPacket packet = {0};
    packet.at_ns = perto_clock_ns();
    [peripheral.identifier getUUIDBytes:packet.identifier];
    packet.dbm = rssi.shortValue;
    NSString *name = data[CBAdvertisementDataLocalNameKey] ?: peripheral.name;
    if (![name getCString:packet.label maxLength:sizeof(packet.label) encoding:NSUTF8StringEncoding])
        packet.label[0] = 0;
    packets[count++] = packet;
}
@end

const void *perto_observer_start(void) {
    @autoreleasepool {
        // TCC terminates processes without a privacy string. A bare CLI build
        // can run the whole simulator, but only a configured .app can scan.
        if (![[NSBundle mainBundle] objectForInfoDictionaryKey:@"NSBluetoothAlwaysUsageDescription"]) {
            return NULL;
        }
        PertoObserver *observer = [[PertoObserver alloc] init];
        observer->queue = dispatch_queue_create("com.verseles.perto.ble", DISPATCH_QUEUE_SERIAL);
        dispatch_sync(observer->queue, ^{
            observer->manager = [[CBCentralManager alloc] initWithDelegate:observer
                queue:observer->queue options:@{CBCentralManagerOptionShowPowerAlertKey: @NO}];
            if (!observer->manager) observer->failure = PertoRadio;
        });
        return CFBridgingRetain(observer);
    }
}

int perto_observer_drain(const void *token, PertoPacket *out, size_t capacity) {
    @autoreleasepool {
        PertoObserver *observer = (__bridge PertoObserver *)token;
        __block int result = 0;
        dispatch_sync(observer->queue, ^{
            if (observer->started && !observer->manager.isScanning && !observer->failure)
                observer->failure = PertoRead;
            result = observer->failure ?: observer->count;
            if (result > 0) {
                if ((size_t)result > capacity) {
                    result = PertoRead;
                } else {
                    memcpy(out, observer->packets, sizeof(PertoPacket) * result);
                }
            }
            observer->count = 0;
        });
        return result;
    }
}

void perto_observer_stop(const void *token) {
    @autoreleasepool {
        PertoObserver *observer = CFBridgingRelease(token);
        dispatch_sync(observer->queue, ^{
            observer->manager.delegate = nil;
            if (observer->manager.isScanning) [observer->manager stopScan];
            observer->manager = nil;
        });
    }
}
