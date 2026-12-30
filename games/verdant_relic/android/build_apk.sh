#!/usr/bin/env bash
set -euo pipefail

# Build VerdantRelic-v0.1.apk using Android SDK Build Tools (zero Gradle download, zero Python).
SDK="${ANDROID_HOME:-/opt/android-sdk}"
BT="$SDK/build-tools/35.0.0"
PLATFORM="$SDK/platforms/android-35/android.jar"
ROOT="$(cd "$(dirname "$0")" && pwd)"
GAME_ROOT="$(cd "$ROOT/.." && pwd)"
WORK="/tmp/verdant_relic_apk_build"
OUT_APK="$GAME_ROOT/website/dist/downloads/VerdantRelic-v0.1.apk"
KS="/tmp/verdant_relic_release.jks"

rm -rf "$WORK"
mkdir -p "$WORK/gen" "$WORK/classes" "$WORK/dex" "$WORK/assets" "$WORK/res/mipmap-xxhdpi" "$GAME_ROOT/website/dist/downloads"

# Copy bundled offline assets
cp "$GAME_ROOT/website/templates/game.html" "$WORK/assets/game.html"
cp "$GAME_ROOT/assets/verdant_relic_logo.jpg" "$WORK/assets/verdant_relic_logo.jpg"

# Generate 192x192 PNG launcher icon from logo via Java ImageIO (zero Python)
cat > "$WORK/MakeIcon.java" <<'EOF'
import java.awt.*;
import java.awt.image.BufferedImage;
import java.io.File;
import javax.imageio.ImageIO;

public class MakeIcon {
    public static void main(String[] args) throws Exception {
        BufferedImage src = ImageIO.read(new File(args[0]));
        int size = 192;
        int minDim = Math.min(src.getWidth(), src.getHeight());
        int sx = (src.getWidth() - minDim) / 2;
        int sy = (src.getHeight() - minDim) / 2;
        BufferedImage dst = new BufferedImage(size, size, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = dst.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.drawImage(src, 0, 0, size, size, sx, sy, sx + minDim, sy + minDim, null);
        g.dispose();
        ImageIO.write(dst, "png", new File(args[1]));
    }
}
EOF
javac "$WORK/MakeIcon.java"
java -Djava.awt.headless=true -cp "$WORK" MakeIcon "$GAME_ROOT/assets/verdant_relic_logo.jpg" "$WORK/res/mipmap-xxhdpi/ic_launcher.png"

# Compile Android resources with aapt2
"$BT/aapt2" compile --dir "$ROOT/res" -o "$WORK/res_base.zip"
"$BT/aapt2" compile --dir "$WORK/res" -o "$WORK/res_icon.zip"

"$BT/aapt2" link \
    -o "$WORK/unsigned.apk" \
    -I "$PLATFORM" \
    --manifest "$ROOT/AndroidManifest.xml" \
    -A "$WORK/assets" \
    --java "$WORK/gen" \
    "$WORK/res_base.zip" \
    "$WORK/res_icon.zip"

# Compile Java sources -> DEX
javac --release 11 -cp "$PLATFORM" -d "$WORK/classes" \
    "$WORK/gen/com/cortinex/verdantrelic/R.java" \
    "$ROOT/src/com/cortinex/verdantrelic/MainActivity.java"

"$BT/d8" --lib "$PLATFORM" --output "$WORK/dex" \
    "$WORK/classes/com/cortinex/verdantrelic/"*.class

# Add classes.dex to APK (using jar from JDK — zero Python)
(cd "$WORK/dex" && jar -uf "$WORK/unsigned.apk" classes.dex)

# Align APK
"$BT/zipalign" -f -p 4 "$WORK/unsigned.apk" "$WORK/aligned.apk"

# Generate signing keystore (outside repo) if absent
if [ ! -f "$KS" ]; then
    keytool -genkeypair -v -keystore "$KS" \
        -alias verdantrelic -keyalg RSA -keysize 2048 -validity 10000 \
        -storepass verdant2026 -keypass verdant2026 \
        -dname "CN=Cortinex Web Studio, O=Cortinex Web Studio, L=Bengaluru, C=IN" >/dev/null 2>&1
fi

# Sign APK with v1/v2/v3 signatures
"$BT/apksigner" sign \
    --ks "$KS" \
    --ks-key-alias verdantrelic \
    --ks-pass pass:verdant2026 \
    --key-pass pass:verdant2026 \
    --out "$OUT_APK" \
    "$WORK/aligned.apk"

# Verify signature & inspect badging
"$BT/apksigner" verify --verbose "$OUT_APK" | head -8
"$BT/aapt2" dump badging "$OUT_APK" | head -12
ls -lh "$OUT_APK"
