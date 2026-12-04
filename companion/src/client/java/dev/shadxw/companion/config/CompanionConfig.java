package dev.shadxw.companion.config;

import java.util.ArrayList;
import java.util.List;

public final class CompanionConfig {
    public int schemaVersion = 1;
    public List<BoardProfile> boardProfiles = new ArrayList<>();
    public String preferredView = "overall_top";
    public String preferredGamemode = "overall";
    public boolean openWithRightShift = true;
}
