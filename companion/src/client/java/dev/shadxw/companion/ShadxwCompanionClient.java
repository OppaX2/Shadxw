package dev.shadxw.companion;

import com.mojang.blaze3d.platform.InputConstants;
import dev.shadxw.companion.config.CompanionConfig;
import dev.shadxw.companion.config.ConfigStore;
import dev.shadxw.companion.gui.MctiersScreen;
import dev.shadxw.companion.gui.MctiersHud;
import dev.shadxw.companion.api.MctiersApi;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.Identifier;

import java.util.List;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ShadxwCompanionClient implements ClientModInitializer {
    public static final String MOD_ID = "shadxw_companion";
    public static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

    private static CompanionConfig config;
    private static KeyMapping openLeaderboardKey;
    private static long nextHudRefreshAt;

    @Override
    public void onInitializeClient() {
        config = ConfigStore.load();
        LOGGER.info("Shadxw Companion initialized. Loaded {} local board profiles.",
                config.boardProfiles.size());

        KeyMapping.Category category = KeyMapping.Category.register(
                Identifier.fromNamespaceAndPath(MOD_ID, "main")
        );

        MctiersHud.register();

        openLeaderboardKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
                "key.shadxw_companion.open_leaderboard",
                InputConstants.Type.KEYSYM,
                InputConstants.KEY_RIGHT_SHIFT,
                category
        ));

        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            while (openLeaderboardKey.consumeClick()) {
                if (client.player != null && client.level != null) {
                    client.setScreen(new MctiersScreen());
                }
            }

            if (client.player != null && client.level != null
                    && System.currentTimeMillis() >= nextHudRefreshAt) {
                String address = client.getCurrentServer() == null
                        ? "singleplayer" : client.getCurrentServer().ip;
                String dimension = client.level.dimension().location().toString();
                if (config.findProfile(address, dimension, "hud") != null) {
                    nextHudRefreshAt = System.currentTimeMillis() + 30_000L;
                    MctiersApi.fetchOverallTop100().exceptionally(error -> {
                        LOGGER.debug("MCTiers HUD refresh failed: {}", error.getMessage());
                        return List.of();
                    });
                } else {
                    nextHudRefreshAt = System.currentTimeMillis() + 5_000L;
                }
            }
        });
    }

    public static CompanionConfig config() {
        return config;
    }

    public static void saveConfig() {
        ConfigStore.save(config);
    }
}
