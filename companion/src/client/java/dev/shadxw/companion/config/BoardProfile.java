package dev.shadxw.companion.config;

public final class BoardProfile {
    public String id = "";
    public String displayName = "New board";
    public String serverAddress = "";
    public String dimension = "minecraft:overworld";
    public String displayType = "world_board";
    public String dataView = "overall_top";
    public String gamemode = "overall";
    public double x;
    public double y;
    public double z;
    public float yaw;
    public float scale = 1.0f;
    public int rowCount = 10;
    public boolean enabled = true;

    public boolean isValid() {
        return id != null && !id.isBlank()
                && displayName != null && displayName.length() <= 48
                && serverAddress != null && serverAddress.length() <= 255
                && dimension != null && dimension.length() <= 96
                && ("world_board".equals(displayType) || "hud".equals(displayType))
                && ("overall_top".equals(dataView) || "gamemode".equals(dataView)
                    || "personal".equals(dataView) || "combined".equals(dataView))
                && gamemode != null && gamemode.matches("[a-z0-9-]{1,32}")
                && Double.isFinite(x) && Math.abs(x) <= 30_000_000
                && Double.isFinite(y) && y >= -2048 && y <= 2048
                && Double.isFinite(z) && Math.abs(z) <= 30_000_000
                && Float.isFinite(yaw)
                && Float.isFinite(scale) && scale >= 0.5f && scale <= 3.0f
                && rowCount >= 1 && rowCount <= 50;
    }
}
