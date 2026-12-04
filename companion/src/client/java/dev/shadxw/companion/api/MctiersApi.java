package dev.shadxw.companion.api;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.io.IOException;
import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;

public final class MctiersApi {
    private static final String BASE = "https://mctiers.net/api/v2";
    private static final String USER_AGENT = "Shadxw-Companion/0.1.0 (+https://github.com/OppaX2/Shadxw)";
    private static final int PAGE_SIZE = 50;
    private static final int MAX_RESPONSE_CHARS = 2 * 1024 * 1024;
    private static final long OVERALL_CACHE_MILLIS = Duration.ofMinutes(2).toMillis();
    private static final Object OVERALL_LOCK = new Object();
    private static volatile CachedOverall overallCache;
    private static CompletableFuture<List<OverallEntry>> overallInFlight;

    private record CachedOverall(List<OverallEntry> entries, long loadedAtMillis) {
    }

    private static final HttpClient CLIENT = HttpClient.newBuilder()
            .connectTimeout(Duration.ofSeconds(8))
            .followRedirects(HttpClient.Redirect.NEVER)
            .build();

    private MctiersApi() {
    }

    public record OverallEntry(String uuid, String name, String region, int points) {
    }

    public record PlayerStatLine(String gamemode, String tier, String position, String detail) {
    }

    public record PlayerSnapshot(String name, String uuid, List<PlayerStatLine> rankings) {
    }

    public static CompletableFuture<List<OverallEntry>> fetchOverallTop100() {
        long now = System.currentTimeMillis();
        CachedOverall cached = overallCache;
        if (cached != null && now - cached.loadedAtMillis() < OVERALL_CACHE_MILLIS) {
            return CompletableFuture.completedFuture(cached.entries());
        }

        synchronized (OVERALL_LOCK) {
            cached = overallCache;
            now = System.currentTimeMillis();
            if (cached != null && now - cached.loadedAtMillis() < OVERALL_CACHE_MILLIS) {
                return CompletableFuture.completedFuture(cached.entries());
            }
            if (overallInFlight != null) {
                return overallInFlight;
            }

            CompletableFuture<List<OverallEntry>> first = fetchOverallPage(0);
            CompletableFuture<List<OverallEntry>> second = fetchOverallPage(50);
            CompletableFuture<List<OverallEntry>> request = first.thenCombine(second, (pageOne, pageTwo) -> {
                List<OverallEntry> combined = new ArrayList<>(100);
                combined.addAll(pageOne);
                combined.addAll(pageTwo);
                return List.copyOf(combined.subList(0, Math.min(100, combined.size())));
            });
            overallInFlight = request;
            request.whenComplete((entries, error) -> {
                synchronized (OVERALL_LOCK) {
                    if (error == null) {
                        overallCache = new CachedOverall(entries, System.currentTimeMillis());
                    }
                    if (overallInFlight == request) {
                        overallInFlight = null;
                    }
                }
            });
            return request;
        }
    }

    /** Returns the last good public leaderboard snapshot without performing I/O. */
    public static List<OverallEntry> cachedOverallTop100() {
        CachedOverall cached = overallCache;
        return cached == null ? List.of() : cached.entries();
    }

    private static CompletableFuture<List<OverallEntry>> fetchOverallPage(int offset) {
        URI uri = URI.create(BASE + "/mode/overall?count=" + PAGE_SIZE + "&from=" + offset);
        return get(uri).thenApply(json -> {
            if (!json.isJsonArray()) {
                throw new CompletionException(new IOException("MCTiers overall response was not an array."));
            }

            List<OverallEntry> entries = new ArrayList<>();
            for (JsonElement element : json.getAsJsonArray()) {
                if (!element.isJsonObject()) {
                    continue;
                }
                JsonObject player = element.getAsJsonObject();
                String uuid = stringValue(player, "uuid");
                String name = stringValue(player, "name");
                if (name.isBlank()) {
                    continue;
                }
                String region = stringValue(player, "region");
                int points = intValue(player, "points", 0);
                entries.add(new OverallEntry(uuid, name, region, points));
            }
            return entries;
        });
    }

    public static CompletableFuture<PlayerSnapshot> fetchPlayerStats(String playerName) {
        if (playerName == null || !playerName.matches("[A-Za-z0-9_]{3,16}")) {
            return CompletableFuture.failedFuture(new IllegalArgumentException("Invalid Minecraft player name."));
        }

        String encodedName = URLEncoder.encode(playerName, StandardCharsets.UTF_8);
        URI profileUri = URI.create(BASE + "/profile/by-name/" + encodedName);

        return get(profileUri).thenCompose(profile -> {
            if (!profile.isJsonObject()) {
                throw new CompletionException(new IOException("MCTiers profile response was not an object."));
            }

            JsonObject object = profile.getAsJsonObject();
            String uuid = firstNonBlank(stringValue(object, "uuid"), stringValue(object, "id"));
            if (uuid.isBlank()) {
                throw new CompletionException(new IOException("MCTiers profile did not contain a UUID."));
            }

            final String canonicalUuid;
            try {
                canonicalUuid = UUID.fromString(uuid).toString();
            } catch (IllegalArgumentException exception) {
                throw new CompletionException(new IOException("MCTiers returned an invalid player UUID."));
            }

            String resolvedName = firstNonBlank(stringValue(object, "name"), playerName);
            URI rankingsUri = URI.create(BASE + "/profile/" + canonicalUuid + "/rankings");
            return get(rankingsUri).thenApply(rankings ->
                    new PlayerSnapshot(resolvedName, canonicalUuid, parseRankings(rankings)));
        });
    }

    private static List<PlayerStatLine> parseRankings(JsonElement root) {
        List<PlayerStatLine> lines = new ArrayList<>();
        JsonElement rankings = root;

        if (rankings != null && rankings.isJsonObject()) {
            JsonObject object = rankings.getAsJsonObject();
            if (object.has("rankings") && object.get("rankings").isJsonObject()) {
                rankings = object.get("rankings");
            }
        }

        if (rankings != null && rankings.isJsonObject()) {
            for (Map.Entry<String, JsonElement> entry : rankings.getAsJsonObject().entrySet()) {
                if (!entry.getValue().isJsonObject()) {
                    lines.add(new PlayerStatLine(entry.getKey(), "-", "-", entry.getValue().toString()));
                    continue;
                }
                JsonObject value = entry.getValue().getAsJsonObject();
                String tier = formatTier(value, "tier", "pos");
                String position = value.has("retired") && value.get("retired").getAsBoolean()
                        ? "Retired" : "Active";
                String peak = formatTier(value, "peak_tier", "peak_pos");
                String detail = "-".equals(peak) ? "" : "Peak " + peak;
                lines.add(new PlayerStatLine(entry.getKey(), tier, position, detail));
            }
        } else if (rankings != null && rankings.isJsonArray()) {
            for (JsonElement element : rankings.getAsJsonArray()) {
                lines.add(new PlayerStatLine("Ranking", "-", "-", element.toString()));
            }
        }

        return List.copyOf(lines);
    }

    private static String formatTier(JsonObject object, String tierKey, String positionKey) {
        if (object == null || !object.has(tierKey) || object.get(tierKey).isJsonNull()) {
            return "-";
        }
        try {
            int tier = object.get(tierKey).getAsInt();
            if (tier < 1 || tier > 5) {
                return "-";
            }
            int position = object.has(positionKey) && !object.get(positionKey).isJsonNull()
                    ? object.get(positionKey).getAsInt() : 0;
            return (position == 0 ? "HT" : "LT") + tier;
        } catch (RuntimeException ignored) {
            return "-";
        }
    }

    private static CompletableFuture<JsonElement> get(URI uri) {
        if (!"https".equalsIgnoreCase(uri.getScheme()) || !"mctiers.net".equalsIgnoreCase(uri.getHost())) {
            return CompletableFuture.failedFuture(new IOException("Blocked non-MCTiers or non-HTTPS URL."));
        }

        HttpRequest request = HttpRequest.newBuilder(uri)
                .timeout(Duration.ofSeconds(15))
                .header("Accept", "application/json")
                .header("User-Agent", USER_AGENT)
                .GET()
                .build();

        return CLIENT.sendAsync(request, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8))
                .thenApply(response -> {
                    if (response.body().length() > MAX_RESPONSE_CHARS) {
                        throw new CompletionException(new IOException("MCTiers response exceeded the size limit."));
                    }
                    int status = response.statusCode();
                    if (status == 429) {
                        throw new CompletionException(new IOException("MCTiers rate limit reached. Try again later."));
                    }
                    if (status < 200 || status >= 300) {
                        throw new CompletionException(new IOException("MCTiers returned HTTP " + status + "."));
                    }
                    try {
                        return JsonParser.parseString(response.body());
                    } catch (RuntimeException exception) {
                        throw new CompletionException(new IOException("MCTiers returned invalid JSON."));
                    }
                });
    }

    private static String stringValue(JsonObject object, String key) {
        if (object == null || !object.has(key) || object.get(key).isJsonNull()) {
            return "";
        }
        try {
            return object.get(key).getAsString();
        } catch (RuntimeException ignored) {
            return "";
        }
    }

    private static int intValue(JsonObject object, String key, int fallback) {
        if (object == null || !object.has(key) || object.get(key).isJsonNull()) {
            return fallback;
        }
        try {
            return object.get(key).getAsInt();
        } catch (RuntimeException ignored) {
            return fallback;
        }
    }

    private static String firstNonBlank(String first, String second) {
        return first == null || first.isBlank() ? second : first;
    }
}
