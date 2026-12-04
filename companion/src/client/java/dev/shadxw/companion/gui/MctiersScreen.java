package dev.shadxw.companion.gui;

import dev.shadxw.companion.ShadxwCompanionClient;
import dev.shadxw.companion.api.MctiersApi;
import dev.shadxw.companion.config.BoardProfile;
import dev.shadxw.companion.config.CompanionConfig;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletionException;
import java.util.UUID;

public final class MctiersScreen extends Screen {
    private enum View {
        OVERALL,
        PERSONAL
    }

    private static final int ROWS_PER_PAGE = 14;

    private View view = View.OVERALL;
    private List<MctiersApi.OverallEntry> overall = List.of();
    private List<MctiersApi.PlayerStatLine> personal = List.of();
    private final List<Button> pagingButtons = new ArrayList<>();
    private boolean loading;
    private String status = "Loading MCTiers data...";
    private String playerName = "";

    private int page;

    public MctiersScreen() {
        super(Component.translatable("screen.shadxw_companion.title"));
    }

    @Override
    protected void init() {
        int center = this.width / 2;
        addRenderableWidget(Button.builder(Component.literal("OVERALL TOP 100"), button -> loadOverall())
                .bounds(center - 205, 48, 132, 22).build());
        addRenderableWidget(Button.builder(Component.literal("MY STATS"), button -> loadPersonal())
                .bounds(center - 68, 48, 100, 22).build());
        addRenderableWidget(Button.builder(Component.literal("SAVE POSITION"), button -> saveWorldBoardPosition())
                .bounds(center + 39, 48, 112, 22).build());
        addRenderableWidget(Button.builder(Component.literal("CLOSE"), button -> onClose())
                .bounds(center + 156, 48, 64, 22).build());
        addRenderableWidget(Button.builder(Component.literal("ENABLE HUD HERE"), button -> saveHudProfile())
                .bounds(center - 90, 75, 180, 20).build());

        pagingButtons.clear();
        pagingButtons.add(addRenderableWidget(Button.builder(Component.literal("PREVIOUS"), button -> {
            if (page > 0) {
                page--;
            }
        }).bounds(center - 205, this.height - 42, 96, 20).build()));
        pagingButtons.add(addRenderableWidget(Button.builder(Component.literal("NEXT"), button -> {
            int maxPage = view == View.OVERALL
                    ? Math.max(0, (overall.size() - 1) / ROWS_PER_PAGE)
                    : 0;
            if (page < maxPage) {
                page++;
            }
        }).bounds(center + 109, this.height - 42, 96, 20).build()));

        loadOverall();
    }


    private void saveWorldBoardPosition() {
        saveBoardProfile("world_board");
    }

    private void saveHudProfile() {
        saveBoardProfile("hud");
    }

    private void saveBoardProfile(String displayType) {
        Minecraft client = Minecraft.getInstance();
        if (client.player == null || client.level == null) {
            status = "Join a world before saving a board position.";
            return;
        }

        ServerData server = client.getCurrentServer();
        String serverAddress = server == null ? "singleplayer" : server.ip;
        BoardProfile profile = new BoardProfile();
        profile.id = UUID.randomUUID().toString();
        profile.displayName = "MCTiers @ "
                + Math.round(client.player.getX()) + ", "
                + Math.round(client.player.getY()) + ", "
                + Math.round(client.player.getZ());
        profile.serverAddress = serverAddress;
        profile.dimension = client.level.dimension().location().toString();
        profile.displayType = displayType;
        profile.dataView = "overall_top";
        profile.gamemode = "overall";
        profile.x = client.player.getX();
        profile.y = client.player.getY();
        profile.z = client.player.getZ();
        profile.yaw = client.player.getYRot();
        profile.rowCount = 10;

        if (!profile.isValid()) {
            status = "The current position could not be saved.";
            return;
        }

        if ("hud".equals(displayType)) {
            ShadxwCompanionClient.config().boardProfiles.removeIf(existing ->
                    existing != null
                            && "hud".equals(existing.displayType)
                            && CompanionConfig.normalizeServer(existing.serverAddress)
                                .equals(CompanionConfig.normalizeServer(serverAddress))
                            && existing.dimension.equals(profile.dimension));
        }
        ShadxwCompanionClient.config().boardProfiles.add(profile);
        ShadxwCompanionClient.saveConfig();
        status = "Saved " + displayType + " profile for " + serverAddress
                + " (" + profile.dimension + ").";
    }

    private void loadOverall() {
        view = View.OVERALL;
        page = 0;
        loading = true;
        status = "Loading the overall Top 100...";
        MctiersApi.fetchOverallTop100().whenComplete((entries, error) ->
                Minecraft.getInstance().execute(() -> {
                    loading = false;
                    if (error != null) {
                        status = errorMessage(error);
                        overall = List.of();
                        return;
                    }
                    overall = entries;
                    status = entries.isEmpty()
                            ? "MCTiers returned an empty leaderboard."
                            : "Loaded " + entries.size() + " players from MCTiers.";
                }));
    }

    private void loadPersonal() {
        view = View.PERSONAL;
        page = 0;
        playerName = Minecraft.getInstance().getUser().getName();
        loading = true;
        status = "Loading stats for " + playerName + "...";
        MctiersApi.fetchPlayerStats(playerName).whenComplete((snapshot, error) ->
                Minecraft.getInstance().execute(() -> {
                    loading = false;
                    if (error != null) {
                        status = errorMessage(error);
                        personal = List.of();
                        return;
                    }
                    personal = snapshot.rankings();
                    status = "MCTiers profile: " + snapshot.name()
                            + "  |  UUID: " + snapshot.uuid();
                    if (personal.isEmpty()) {
                        status += "  |  No rankings returned.";
                    }
                }));
    }

    private static String errorMessage(Throwable error) {
        Throwable current = error;
        while ((current instanceof CompletionException || current.getCause() != null)
                && current.getCause() != null) {
            current = current.getCause();
        }
        String message = current.getMessage();
        return message == null || message.isBlank() ? "Could not load MCTiers data." : message;
    }

    @Override
    public void render(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        super.render(graphics, mouseX, mouseY, partialTick);

        int panelWidth = Math.min(560, this.width - 32);
        int left = (this.width - panelWidth) / 2;
        int top = 108;
        int bottom = this.height - 55;

        graphics.fill(left, top, left + panelWidth, bottom, 0xE9090B0F);
        graphics.renderOutline(left, top, panelWidth, bottom - top, 0xFF343941);
        graphics.drawString(this.font, this.title, left + 16, top + 14, 0xFFFFFFFF, false);
        graphics.drawString(this.font, status, left + 16, top + 32, loading ? 0xFFFFC45C : 0xFF9BA4B2, false);

        if (view == View.OVERALL) {
            renderOverall(graphics, left, top, panelWidth);
        } else {
            renderPersonal(graphics, left, top, panelWidth);
        }

        int maxPage = view == View.OVERALL
                ? Math.max(0, (overall.size() - 1) / ROWS_PER_PAGE)
                : 0;
        graphics.drawCenteredString(this.font,
                "Page " + (page + 1) + " / " + (maxPage + 1),
                this.width / 2, this.height - 35, 0xFF9BA4B2);
    }

    private void renderOverall(GuiGraphics graphics, int left, int top, int panelWidth) {
        int rowTop = top + 62;
        graphics.drawString(this.font, "#", left + 18, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "PLAYER", left + 58, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "REGION", left + panelWidth - 142, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "POINTS", left + panelWidth - 75, rowTop, 0xFF777F8B, false);

        int start = page * ROWS_PER_PAGE;
        int end = Math.min(overall.size(), start + ROWS_PER_PAGE);
        for (int index = start; index < end; index++) {
            MctiersApi.OverallEntry entry = overall.get(index);
            int y = rowTop + 17 + ((index - start) * 18);
            if ((index - start) % 2 == 0) {
                graphics.fill(left + 10, y - 3, left + panelWidth - 10, y + 13, 0x442A3038);
            }
            graphics.drawString(this.font, Integer.toString(index + 1), left + 18, y, 0xFF9099A6, false);
            graphics.drawString(this.font, entry.name(), left + 58, y, 0xFFE7EAF0, false);
            graphics.drawString(this.font, entry.region(), left + panelWidth - 142, y, 0xFF9BA4B2, false);
            graphics.drawString(this.font, Integer.toString(entry.points()), left + panelWidth - 75, y, 0xFFFFFFFF, false);
        }
    }

    private void renderPersonal(GuiGraphics graphics, int left, int top, int panelWidth) {
        int rowTop = top + 64;
        if (personal.isEmpty() && !loading) {
            graphics.drawString(this.font, "No ranking entries were returned for " + playerName + ".",
                    left + 16, rowTop, 0xFFB4BBC5, false);
            return;
        }

        graphics.drawString(this.font, "GAMEMODE", left + 18, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "TIER", left + 230, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "POSITION", left + 315, rowTop, 0xFF777F8B, false);
        graphics.drawString(this.font, "PEAK", left + 420, rowTop, 0xFF777F8B, false);

        int end = Math.min(personal.size(), ROWS_PER_PAGE);
        for (int index = 0; index < end; index++) {
            MctiersApi.PlayerStatLine line = personal.get(index);
            int y = rowTop + 18 + index * 18;
            graphics.drawString(this.font, line.gamemode(), left + 18, y, 0xFFE7EAF0, false);
            graphics.drawString(this.font, line.tier(), left + 230, y, 0xFFB9C9FF, false);
            graphics.drawString(this.font, line.position(), left + 315, y, 0xFFB4BBC5, false);
            graphics.drawString(this.font, line.detail(), left + 420, y, 0xFF8F98A6, false);
        }
    }

    @Override
    public boolean isPauseScreen() {
        return true;
    }
}
