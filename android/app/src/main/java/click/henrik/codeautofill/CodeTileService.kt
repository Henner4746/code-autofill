package click.henrik.codeautofill

import android.graphics.drawable.Icon
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * Quick Settings tile "Codehop". While the panel is open it shows the newest fresh, trusted code's service and age
 * (the digits only appear once copied, never on the tile). A tap copies that code (sensitive clip, cleared at
 * expiry) and starts a mail burst; with no such code the tile is inactive and a tap only checks mail.
 * Spam, unverified and bank/TAN codes never appear here: they need a tap in the app or notification.
 * Needs no permission beyond the BIND_QUICK_SETTINGS_TILE binding declared in the manifest.
 */
class CodeTileService : TileService() {
    private val main = Handler(Looper.getMainLooper())
    private val onCodes: () -> Unit = { main.post { update() } }

    /** Keeps the age current while the panel is open. */
    private val tick = object : Runnable {
        override fun run() {
            update()
            main.postDelayed(this, 15_000)
        }
    }

    override fun onStartListening() {
        super.onStartListening()
        CodeRepo.listen(onCodes)
        main.removeCallbacks(tick)
        main.post(tick)
    }

    override fun onStopListening() {
        CodeRepo.unlisten(onCodes)
        main.removeCallbacks(tick)
        super.onStopListening()
    }

    override fun onClick() {
        super.onClick()
        // On the lock screen the code is only copied after the user unlocked
        if (isLocked) unlockAndRun { act() } else act()
    }

    private fun act() {
        // A code is about to be needed: poll mail every 3 s for the next 2 minutes
        SyncService.burst(this)
        // Android 13+ confirms a copy itself (clipboard overlay), so the toast would only repeat it
        CodeRepo.fresh().firstOrNull()?.let { CodeRepo.copyByUser(this, it, silent = Build.VERSION.SDK_INT >= 33) }
        update()
    }

    private fun update() {
        val tile = qsTile ?: return
        val c = CodeRepo.fresh().firstOrNull()
        tile.icon = Icon.createWithResource(this, R.drawable.ic_tile)
        tile.label = getString(R.string.app_name)
        if (c == null) {
            tile.state = Tile.STATE_INACTIVE
            tile.subtitle = getString(R.string.tile_check_mail)
            tile.contentDescription = getString(R.string.tile_check_mail_a11y)
        } else {
            val subtitle = getString(R.string.joined, c.displayName, c.ageText(this))
            tile.state = Tile.STATE_ACTIVE
            tile.subtitle = subtitle
            tile.contentDescription = getString(R.string.tile_copy_a11y, subtitle)
        }
        tile.updateTile()
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        CodeRepo.unlisten(onCodes)
        super.onDestroy()
    }
}
