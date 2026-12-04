package dev.shadxw.companion.gui;

import dev.shadxw.companion.ShadxwCompanionClient;
import dev.shadxw.companion.api.MctiersApi;
import dev.shadxw.companion.config.BoardProfile;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.fabricmc.fabric.api.client.rendering.v1.hud.VanillaHudElements;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.resources.Identifier;

import java.util.List;

public final class MctiersHud {
    private static final int PANEL_BACKGROUND = 0xD90A0B0E;
    private static final int PANEL_BORDER = 0xFF353A43;
    private static final int TEXT_MAIN = 0xFFF0F2F5;
    private static final int TEXT_MUTED = 0xFF9BA4B2;

    private MctiersHud() {
    }

    public static void register() {
        HudElementRegistry.attachElementBefore(
                VanillaHudElements.CHAT,
                Identifier.fromNamespaceAndPath(ShadxwCompanionClient.MOD_ID, "mctiers_hud"),
                MctiersHud::render
        );
    }

    private static void render(GuiGraphics graphics, net.minecraft.client.DeltaTracker deltaTracker) {
        Minecraft client = Minecraft.getInstance();
        if (client.player == null || client.level == null) {
            return;
        }

        String serverAddress = client.getCurrentServer() == null
                ? "singleplayer"
                : client.getCurrentServer().ip;
        String dimension = client.level.dimension().location().toString();
        BoardProfile profile = ShadxwCompanionClient.config()
                .findProfile(serverAddress, dimension, "hud");
        if (profile == null) {
            return;
        }

        List<MctiersApi.OverallEntry> entries = MctiersApi.cachedOverallTop100();
        if (entries.isEmpty()) {
            return;
        }

        int rows = Math.min(profile.rowCount, Math.min(10, entries.size()));
        int panelWidth = 188;
        int panelHeight = 42 + rows * 17;
        int left = 10;
        int top = 10;

        graphics.fill(left, top, left + panelWidth, top + panelHeight, PANEL_BACKGROUND);
        graphics.renderOutline(left, top, panelWidth, panelHeight, PANEL_BORDER);
        graphics.drawString(client.font, "MCTIERS  /  OVERALL", left + 10, top + 8, TEXT_MAIN, false);
        graphics.drawString(client.font, "TOP " + rows, left + panelWidth - 44, top + 8, TEXT_MUTED, false);
        graphics.fill(left + 9, top + 23, left + panelWidth - 9, top + 24, 0x553F4651);

        for (int index = 0; index < rows; index++) {
            MctiersApi.OverallEntry entry = entries.get(index);
            int y = top + 30 + index * 17;
            graphics.drawString(client.font, Integer.toString(index + 1), left + 10, y, TEXT_MUTED, false);
            graphics.drawString(client.font, trim(client, entry.name(), 92), left + 36, y, TEXT_MAIN, false);
            graphics.drawString(client.font, Integer.toString(entry.points()), left + panelWidth - 42, y,
                    TEXT_MAIN, false);
        }
    }

    private static String trim(Minecraft client, String value, int maxWidth) {
        if (value == null) {
            return "";
        }
        if (client.font.width(value) <= maxWidth) {
            return value;
        }
        String trimmed = value;
        while (!trimmed.isEmpty() && client.font.width(trimmed + "...") > maxWidth) {
            trimmed = trimmed.substring(0, trimmed.length() - 1);
        }
        return trimmed + "...";
    }
}
