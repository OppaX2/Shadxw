package dev.shadxw.companion.config;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

public final class CompanionConfig {
    public int schemaVersion = 1;
    public List<BoardProfile> boardProfiles = new ArrayList<>();
    public String preferredView = "overall_top";
    public String preferredGamemode = "overall";
    public boolean openWithRightShift = true;

    public BoardProfile findProfile(String serverAddress, String dimension, String displayType) {
        String normalizedServer = normalizeServer(serverAddress);
        String normalizedDimension = dimension == null ? "" : dimension.trim();

        return boardProfiles.stream()
                .filter(profile -> profile != null && profile.enabled && profile.isValid())
                .filter(profile -> displayType.equals(profile.displayType))
                .filter(profile -> normalizeServer(profile.serverAddress).equals(normalizedServer))
                .filter(profile -> profile.dimension.equals(normalizedDimension))
                .findFirst()
                .orElse(null);
    }

    public static String normalizeServer(String address) {
        return address == null ? "" : address.trim().toLowerCase(Locale.ROOT);
    }
}
