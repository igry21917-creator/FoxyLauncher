package foxy.coop;

import com.aerohide.offlinelan.Offlinelan;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.screen.v1.ScreenEvents;
import net.fabricmc.fabric.api.client.screen.v1.Screens;
import net.minecraft.class_2561; // Text
import net.minecraft.class_436;  // OpenToLanScreen
import net.minecraft.class_5676; // CyclingButtonWidget

// Fabric intermediary names. This entrypoint is loaded only for a Friends host.
public final class FoxyLan implements ClientModInitializer {
    private java.lang.ref.WeakReference<class_436> previous = new java.lang.ref.WeakReference<>(null);
    private boolean online;

    @Override
    public void onInitializeClient() {
        // OfflineLAN resets its option in OpenToLanScreen.init, including on resize.
        ScreenEvents.BEFORE_INIT.register((client, screen, width, height) -> {
            if (screen instanceof class_436 lan) {
                // Keep a player's explicit change when the same menu is resized.
                online = previous.get() == lan && Offlinelan.onlineMode;
                previous = new java.lang.ref.WeakReference<>(lan);
            }
        });
        ScreenEvents.AFTER_INIT.register((client, screen, width, height) -> {
            if (!(screen instanceof class_436)) return;
            String label = class_2561.method_43471("offlinelan.toggleText").getString();
            for (var widget : Screens.getButtons(screen)) {
                if (widget instanceof class_5676<?> toggle
                        && toggle.method_32603() instanceof Boolean
                        && widget.method_25369().getString().contains(label)) {
                    applyMode(toggle);
                    return;
                }
            }
        });
    }

    @SuppressWarnings("unchecked")
    private void applyMode(class_5676<?> toggle) {
        ((class_5676<Boolean>) toggle).method_32605(online);
        Offlinelan.onlineMode = online;
        System.out.println("[FoxyLauncher] LAN online mode = " + online);
    }
}
