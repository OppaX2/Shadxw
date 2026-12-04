package dev.shadxw.companion.config;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import net.fabricmc.loader.api.FabricLoader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;

public final class ConfigStore {
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
    private static final long MAX_CONFIG_BYTES = 256 * 1024;

    private ConfigStore() {
    }

    public static CompanionConfig load() {
        Path path = configPath();
        try {
            if (!Files.exists(path)) {
                CompanionConfig fresh = new CompanionConfig();
                save(fresh);
                return fresh;
            }

            long size = Files.size(path);
            if (size > MAX_CONFIG_BYTES) {
                throw new IOException("Companion config exceeds the size limit.");
            }

            String json = Files.readString(path, StandardCharsets.UTF_8);
            CompanionConfig config = GSON.fromJson(json, CompanionConfig.class);
            if (config == null || config.schemaVersion != 1) {
                throw new IOException("Unsupported companion config schema.");
            }
            if (config.boardProfiles == null) {
                config.boardProfiles = new ArrayList<>();
            }
            config.boardProfiles.removeIf(profile -> profile == null || !profile.isValid());
            if (config.boardProfiles.size() > 50) {
                config.boardProfiles = new ArrayList<>(config.boardProfiles.subList(0, 50));
            }
            if (!"overall_top".equals(config.preferredView)
                    && !"gamemode".equals(config.preferredView)
                    && !"personal".equals(config.preferredView)
                    && !"combined".equals(config.preferredView)) {
                config.preferredView = "overall_top";
            }
            if (config.preferredGamemode == null
                    || !config.preferredGamemode.matches("[a-z0-9-]{1,32}")) {
                config.preferredGamemode = "overall";
            }
            return config;
        } catch (Exception exception) {
            ShadxwConfigLog.warn("Could not load companion config; using safe defaults.", exception);
            return new CompanionConfig();
        }
    }

    public static synchronized void save(CompanionConfig config) {
        Path path = configPath();
        try {
            Files.createDirectories(path.getParent());
            String json = GSON.toJson(config);
            if (json.getBytes(StandardCharsets.UTF_8).length > MAX_CONFIG_BYTES) {
                throw new IOException("Companion config exceeds the size limit.");
            }
            Path temporary = path.resolveSibling(path.getFileName() + ".tmp");
            Files.writeString(temporary, json, StandardCharsets.UTF_8);
            try {
                Files.move(temporary, path, java.nio.file.StandardCopyOption.REPLACE_EXISTING,
                        java.nio.file.StandardCopyOption.ATOMIC_MOVE);
            } catch (IOException atomicMoveUnsupported) {
                Files.move(temporary, path, java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            }
        } catch (IOException exception) {
            ShadxwConfigLog.warn("Could not save companion config.", exception);
        }
    }

    private static Path configPath() {
        return FabricLoader.getInstance().getConfigDir().resolve("shadxw-companion.json");
    }

    private static final class ShadxwConfigLog {
        private static void warn(String message, Exception exception) {
            org.slf4j.LoggerFactory.getLogger("shadxw_companion.config").warn(message, exception);
        }
    }
}
