package click.henrik.codeautofill

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Rect
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.text.Editable
import android.text.SpannableString
import android.text.Spanned
import android.text.TextWatcher
import android.text.format.DateUtils
import android.text.style.TtsSpan
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.accessibility.AccessibilityNodeInfo
import android.view.autofill.AutofillManager
import android.widget.Button
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import androidx.annotation.ColorRes
import androidx.annotation.DrawableRes
import click.henrik.codeautofill.core.PairingCheck
import click.henrik.codeautofill.core.PairingReason
import click.henrik.codeautofill.core.checkPairing
import click.henrik.codeautofill.core.pcConnected
import click.henrik.codeautofill.core.pcConnectedUntil
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * The main screen (layout in res/layout/activity_main.xml): the latest code first, then earlier codes, setup,
 * accounts, the clipboard switch, advanced settings and privacy. While a code is shown, a one-second tick keeps
 * its expiry countdown and the ages current; without one the screen wakes only for the next real deadline (see
 * [nextTickMs]), and new codes and background status changes refresh it through their listeners. Sections are
 * rebuilt only when their content changed, so TalkBack focus and typed text are not lost. A refresh stays cheap:
 * texts are built only when their inputs change (see [PcInputs]) and set only when they differ, and permissions
 * and system settings are read again when the screen comes back or gets focus, otherwise at most every 30 s
 * (see [readSystem]).
 */
class MainActivity : Activity() {
    /** First used after the layout is inflated, by when [onCreate]'s background task has opened the file. */
    private val prefs by lazy { Prefs(this) }

    private lateinit var status: TextView
    private lateinit var hero: View
    private lateinit var heroService: TextView
    private lateinit var heroMeta: TextView
    private lateinit var heroCode: TextView
    private lateinit var heroCaution: TextView
    private lateinit var heroCautionHint: TextView
    private lateinit var heroProgress: ProgressBar
    private lateinit var heroExpiry: TextView
    private lateinit var heroCopy: View
    private lateinit var heroCopyLabel: TextView
    private lateinit var empty: View
    private lateinit var emptySourcesLabel: View
    private lateinit var emptySources: LinearLayout
    private lateinit var earlierTitle: View
    private lateinit var earlier: LinearLayout
    private lateinit var setupSummary: View
    private lateinit var setupIcon: ImageView
    private lateinit var setupText: TextView
    private lateinit var setupChevron: ImageView
    private lateinit var setupItems: LinearLayout
    private lateinit var accounts: LinearLayout
    private lateinit var advanced: View
    private lateinit var advancedToggle: View
    private lateinit var advancedChevron: ImageView
    private lateinit var advancedSummary: TextView
    private lateinit var pcStatus: TextView
    private lateinit var urlField: EditText
    private lateinit var tokenField: EditText
    private lateinit var clientFields: Map<Provider, EditText>
    private lateinit var updateStatus: TextView
    private lateinit var updateCheck: Button

    /** The APK from GitHub with the release signature: the Updates block in Advanced is shown (see [Updates]). */
    private var updatesShown = false

    private val main = Handler(Looper.getMainLooper())

    /** [refresh] schedules the next tick itself (see [scheduleTick]). */
    private val tick = Runnable { refresh() }

    /** New or used codes ([CodeRepo]) and background status changes ([StatusEvents]). */
    private val onCodes: () -> Unit = { runOnUiThread { refresh() } }

    /** Between onResume and onPause: only then does [refresh] schedule the next tick. */
    private var resumed = false

    /** Until when (wall clock) the PC counts as connected unless it answers again; 0 when it is not connected. */
    private var pcConnectedUntil = 0L

    private val resetCopyLabel = Runnable { setCopyLabel(copied = false) }

    /** What is on screen now; a section is rebuilt only when its key changes. */
    private var shownCodes: List<String>? = null
    private var setupKey = ""
    private var accountsKey: List<Triple<AccountState?, String?, Boolean>>? = null
    private var sourcesKey = ""
    private var heroShown: Code? = null
    private val earlierRows = mutableListOf<Row>()

    /** An earlier code on screen, with the meta line last set, so the tick only touches it once a minute. */
    private class Row(val code: Code, val view: View, val meta: TextView) {
        var metaText = ""
    }

    /** Permissions and system settings the checklist and the header show (see [readSystem]). */
    private data class SystemState(
        val sms: Boolean,
        val smsBlocked: Boolean,
        val notifications: Boolean,
        val battery: Boolean,
        val autofill: Boolean,
    )

    /** Last [readSystem] result and when it was read (uptime); null means "read again on the next refresh". */
    private var system: SystemState? = null
    private var systemReadAt = 0L

    /** A hardware feature: it cannot change while the app runs. */
    private val hasTelephony by lazy { packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY) }

    private var setupExpanded = false

    /** An SMS request was denied in this session; together with [smsBlocked] it shows the restricted-settings helper. */
    private var smsDenied = false
    private var notificationsRefused = false

    private enum class AccountState { SIGNED_OUT, WATCHING, EXPIRED, ERROR }

    /** Connection to the paired PC as shown on screen. */
    private class PcState(val icon: Int, val tint: Int, val text: String, val connected: Boolean)

    /**
     * What the PC status, the header, the checklist and the empty state are built from. Every refresh compares
     * these small values and builds texts and views again only when one of them changed.
     */
    private data class PcInputs(val configured: Boolean, val url: String, val error: String, val connected: Boolean)
    private data class HeaderInputs(
        val expired: Provider?,
        val left: Int,
        val sms: Boolean,
        val watching: List<Provider>,
        val pcConnected: Boolean,
    )
    private data class StepsInputs(val sys: SystemState, val testShown: Boolean, val smsDenied: Boolean)
    private data class SourcesInputs(val acc: Map<Provider, AccountState>, val emails: List<String?>, val pc: PcState, val sms: Boolean)

    private var pcInputs: PcInputs? = null
    private var pcCached: PcState? = null
    private var pcShown: PcState? = null
    private var headerInputs: HeaderInputs? = null
    private var stepsInputs: StepsInputs? = null
    private var stepsCached: List<Step> = emptyList()
    private var sourcesInputs: SourcesInputs? = null
    private var setupRendered: List<Step>? = null
    private var setupRenderedExpanded = false

    private class Step(
        val id: String,
        val done: Boolean,
        val optional: Boolean,
        val title: Int,
        val reason: Int,
        val action: Int,
        /** Keeps its button once done (an action that can be repeated, like sending a test code). */
        val repeatable: Boolean = false,
        /** Shown instead of "Done" when the step is done. */
        val doneText: Int = R.string.done,
        val run: () -> Unit,
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Off the main thread and while the layout is inflated: opening the settings file, the first look at the
        // stored sign-ins (which decrypts them with the Keystore; later reads come from memory) and creating the
        // notification channels (three binder calls)
        val app = applicationContext
        background.execute {
            Prefs(app).clipboard
            Notifier.channels(app)
            if (SyncService.shouldRun(app)) SyncService.start(app)
        }
        setContentView(R.layout.activity_main)
        bindViews()
        // Only for a fresh start: after a rotation the same intent must not ask again.
        if (savedInstanceState == null) handlePairing(intent)
    }

    @Deprecated("Result of the browser sign-in (AppAuth)")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        Accounts.handleResult(this, requestCode, data) { p, error ->
            runOnUiThread {
                if (error == null) {
                    toast(getString(R.string.signin_ok, p.label))
                    SyncService.burst(this)
                } else {
                    toast(getString(R.string.signin_failed, p.label, error))
                }
                refresh()
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handlePairing(intent)
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        CodeRepo.listen(onCodes)
        StatusEvents.listen(onCodes)
        // App opened: a code is probably about to be needed, so poll faster for a short while
        val app = applicationContext
        background.execute { SyncService.burst(app) }
        // Back from the system settings or a permission dialog: read them again
        system = null
        main.removeCallbacks(tick)
        main.post(tick)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // Focus comes back after the notification shade, a dialog or the other window in split screen, where
        // permissions and settings may have been changed
        if (hasFocus && system != null) {
            system = null
            refresh()
        }
    }

    override fun onPause() {
        resumed = false
        CodeRepo.unlisten(onCodes)
        StatusEvents.unlisten(onCodes)
        main.removeCallbacks(tick)
        super.onPause()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        val denied = grantResults.isNotEmpty() && grantResults[0] != PackageManager.PERMISSION_GRANTED
        val perm = permissions.firstOrNull()
        // Any denied SMS request shows the restricted-settings helper: for apps installed as an APK on Android 13+
        // the request is refused without a dialog, and App info is where it is unlocked.
        if (denied && requestCode == REQ_SMS) smsDenied = true
        // Notifications denied without a dialog ("don't ask again"): the step opens the system settings instead
        if (denied && perm != null && requestCode == REQ_NOTIFICATIONS && !shouldShowRequestPermissionRationale(perm)) {
            notificationsRefused = true
        }
        system = null
        refresh()
    }

    /**
     * codeautofill://pair?url=http://192.168.x.x:47823&token=... (sent from the PC via adb).
     * Any app or web page can fire this link, so nothing is stored until the user confirms, and
     * only hosts on the local network or Tailscale are accepted (see [checkPairing]).
     */
    private fun handlePairing(intent: Intent?) {
        val uri = intent?.data ?: return
        if (uri.scheme != "codeautofill" || uri.host != "pair") return
        val url = uri.getQueryParameter("url").orEmpty()
        val token = uri.getQueryParameter("token").orEmpty()
        when (val check = checkPairing(url, token)) {
            is PairingCheck.Ok -> AlertDialog.Builder(this)
                .setTitle(getString(R.string.pair_confirm_title, check.display))
                .setMessage(getString(R.string.pair_confirm_text, check.display))
                .setPositiveButton(R.string.pair_confirm_button) { _, _ -> applyPairing(check) }
                .setNegativeButton(android.R.string.cancel, null)
                .show()
            is PairingCheck.Rejected -> AlertDialog.Builder(this)
                .setTitle(R.string.pair_rejected_title)
                .setMessage(
                    when (check.reason) {
                        PairingReason.HOST_NOT_ALLOWED -> getString(R.string.pair_rejected_host, check.display ?: "")
                        PairingReason.BAD_TOKEN -> getString(R.string.pair_rejected_token)
                        PairingReason.BAD_URL -> getString(R.string.pair_invalid)
                    },
                )
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    private fun applyPairing(ok: PairingCheck.Ok) {
        prefs.url = ok.url
        prefs.token = ok.token
        urlField.setText(prefs.url)
        tokenField.setText(prefs.token)
        SyncService.start(this)
        toast(getString(R.string.paired))
        refresh()
    }

    // ---------------------------------------------------------------- Setup of the views

    private fun bindViews() {
        val scroll = findViewById<View>(R.id.scroll)
        // Edge to edge (enforced from targetSdk 35): keep the content clear of the system bars and the keyboard
        scroll.setOnApplyWindowInsetsListener { v, insets ->
            val bars = insets.getInsets(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime(),
            )
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            if (insets.isVisible(WindowInsets.Type.ime())) {
                v.findFocus()?.let { f -> v.post { f.requestRectangleOnScreen(Rect(0, 0, f.width, f.height)) } }
            }
            insets
        }

        status = findViewById(R.id.status)
        hero = findViewById(R.id.hero)
        heroService = findViewById(R.id.hero_service)
        heroMeta = findViewById(R.id.hero_meta)
        heroCode = findViewById(R.id.hero_code)
        heroCaution = findViewById(R.id.hero_caution)
        heroCautionHint = findViewById(R.id.hero_caution_hint)
        heroProgress = findViewById(R.id.hero_progress)
        heroExpiry = findViewById(R.id.hero_expiry)
        heroCopy = findViewById(R.id.hero_copy)
        heroCopyLabel = findViewById(R.id.hero_copy_label)
        empty = findViewById(R.id.empty)
        emptySourcesLabel = findViewById(R.id.empty_sources_label)
        emptySources = findViewById(R.id.empty_sources)
        earlierTitle = findViewById(R.id.earlier_title)
        earlier = findViewById(R.id.earlier)
        setupSummary = findViewById(R.id.setup_summary)
        setupIcon = findViewById(R.id.setup_icon)
        setupText = findViewById(R.id.setup_text)
        setupChevron = findViewById(R.id.setup_chevron)
        setupItems = findViewById(R.id.setup_items)
        accounts = findViewById(R.id.accounts)
        advanced = findViewById(R.id.advanced)
        advancedToggle = findViewById(R.id.advanced_toggle)
        advancedChevron = findViewById(R.id.advanced_chevron)
        advancedSummary = findViewById(R.id.advanced_summary)
        pcStatus = findViewById(R.id.pc_status)
        urlField = findViewById(R.id.url)
        // The visible label above (labelFor) names the field; the hint is only an example of the format
        urlField.hint = getString(R.string.url_hint)
        tokenField = findViewById(R.id.token)
        clientFields = mapOf(
            Provider.GOOGLE to findViewById(R.id.client_google),
            Provider.MICROSOFT to findViewById(R.id.client_microsoft),
        )

        // Rounded cards clip the ripples of their rows
        for (id in intArrayOf(R.id.earlier, R.id.setup, R.id.accounts, R.id.advanced_card, R.id.privacy)) {
            findViewById<View>(id).clipToOutline = true
        }

        setCopyLabel(copied = false)
        announceAsButton(heroCopy)
        heroCopy.setOnClickListener { v -> heroShown?.let { copy(it, v, fromHero = true) } }

        setupSummary.setOnClickListener {
            setupExpanded = !setupExpanded
            setupKey = ""
            refresh()
        }

        findViewById<Switch>(R.id.clipboard).apply {
            isChecked = prefs.clipboard
            setOnCheckedChangeListener { _, v -> prefs.clipboard = v }
        }

        showAdvanced(false)
        advancedToggle.setOnClickListener { showAdvanced(advanced.visibility != View.VISIBLE) }
        urlField.setText(prefs.url)
        // A password field defaults to a monospace font; keep the hint in the same font as the other fields
        tokenField.typeface = Typeface.DEFAULT
        tokenField.setText(prefs.token)
        findViewById<Button>(R.id.save).setOnClickListener {
            prefs.url = urlField.text.toString()
            prefs.token = tokenField.text.toString()
            // Unpaired: the service notices at once (and stops if nothing else is left to do)
            if (prefs.configured) SyncService.start(this) else SyncService.wake()
            toast(getString(R.string.saved))
            refresh()
        }
        // Own OAuth client IDs (e.g. a personal Google project without the warning screen), saved as they are
        // typed: the sign-in buttons use them right away, also without leaving the field first
        for ((p, field) in clientFields) {
            field.setText(prefs.clientIdOverride(p))
            field.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                override fun afterTextChanged(s: Editable?) {
                    val v = s?.toString().orEmpty().trim()
                    if (v != prefs.clientIdOverride(p)) prefs.setClientIdOverride(p, v)
                }
            })
        }

        bindUpdates()

        findViewById<View>(R.id.privacy).setOnClickListener { showPrivacy() }
        // From the build instead of the package manager: no binder call while the screen starts
        findViewById<TextView>(R.id.version).text = getString(R.string.version, BuildConfig.VERSION_NAME)
    }

    /** Updates in Advanced: only when this build updates itself from GitHub ([Updates.enabled]). */
    private fun bindUpdates() {
        updateStatus = findViewById(R.id.update_status)
        updateCheck = findViewById(R.id.update_check)
        updatesShown = Updates.enabled(this)
        if (!updatesShown) return
        findViewById<View>(R.id.updates).visibility = View.VISIBLE
        val app = applicationContext
        // Named here: inside the Switch's apply block, "background" would be the view's background drawable
        val executor = background
        findViewById<Switch>(R.id.update_auto).apply {
            isChecked = prefs.updateAuto
            setOnCheckedChangeListener { _, v ->
                prefs.updateAuto = v
                executor.execute { if (v) Updates.ensureScheduled(app) else Updates.cancelJobs(app) }
            }
        }
        updateCheck.setOnClickListener {
            val ready = Updates.readyVersion(this)
            if (ready != null && Updates.result(this) == UpdateResult.READY) {
                startActivity(Intent(this, UpdateActivity::class.java))
            } else if (!Updates.checking) {
                // Seconds over a slow network: a thread of its own, not the startup executor
                thread(name = "update-check") { Updates.updater().use { Updates.check(app, null, it) } }
            }
        }
    }

    /** Version, last check and its result, and what the button does: check, wait, or install the ready update. */
    private fun renderUpdates() {
        if (!updatesShown) return
        val version = BuildConfig.VERSION_NAME
        val result = Updates.result(this)
        val detail = Updates.detail(this)
        val ready = Updates.readyVersion(this)?.takeIf { result == UpdateResult.READY }
        val last = Updates.lastCheck(this)
        val text = when {
            Updates.checking -> getString(R.string.update_checking)
            ready != null -> getString(R.string.update_result_ready, ready)
            last <= 0 || result == UpdateResult.NONE -> getString(R.string.update_never, version)
            else -> {
                val what = when (result) {
                    UpdateResult.UP_TO_DATE, UpdateResult.NONE, UpdateResult.READY -> getString(R.string.update_result_up_to_date)
                    UpdateResult.NO_APK -> getString(R.string.update_result_no_apk, detail)
                    UpdateResult.RATE_LIMITED -> getString(R.string.update_result_rate_limited)
                    UpdateResult.OFFLINE -> getString(R.string.update_result_offline)
                    UpdateResult.FAILED -> getString(R.string.update_result_failed, detail)
                }
                val now = System.currentTimeMillis()
                val ago = if (now - last in 0 until 60_000) {
                    getString(R.string.age_now)
                } else {
                    DateUtils.getRelativeTimeSpanString(last, now, DateUtils.MINUTE_IN_MILLIS)
                }
                getString(R.string.update_last, version, ago, what)
            }
        }
        if (updateStatus.text.toString() != text) updateStatus.text = text
        val button = when {
            Updates.checking -> getString(R.string.update_checking)
            ready != null -> getString(R.string.update_install, ready)
            else -> getString(R.string.update_check)
        }
        if (updateCheck.text.toString() != button) updateCheck.text = button
        updateCheck.isEnabled = !Updates.checking
    }

    /** Advanced section open or closed; while open, its live PC status is shown inside instead of in the header. */
    private fun showAdvanced(show: Boolean) {
        advanced.visibility = if (show) View.VISIBLE else View.GONE
        advancedSummary.visibility = if (show) View.GONE else View.VISIBLE
        setExpanded(advancedToggle, advancedChevron, show)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_ADVANCED, advanced.visibility == View.VISIBLE)
        outState.putBoolean(STATE_SETUP, setupExpanded)
        outState.putBoolean(STATE_SMS_DENIED, smsDenied)
    }

    override fun onRestoreInstanceState(savedInstanceState: Bundle) {
        super.onRestoreInstanceState(savedInstanceState)
        showAdvanced(savedInstanceState.getBoolean(STATE_ADVANCED))
        setupExpanded = savedInstanceState.getBoolean(STATE_SETUP)
        smsDenied = savedInstanceState.getBoolean(STATE_SMS_DENIED)
    }

    private fun showPrivacy() {
        AlertDialog.Builder(this)
            .setTitle(R.string.privacy_title)
            .setMessage(R.string.privacy_text)
            .setPositiveButton(android.R.string.ok, null)
            .setNeutralButton(R.string.privacy_full) { _, _ -> open(Intent(Intent.ACTION_VIEW, Uri.parse(getString(R.string.privacy_url)))) }
            .show()
    }

    // ---------------------------------------------------------------- Rendering

    private fun refresh() {
        val codes = CodeRepo.recent()
        val ids = codes.map { "${it.id}:${it.used}" }
        if (ids != shownCodes) renderCodes(codes) else updateTimes()

        val now = SystemClock.uptimeMillis()
        val sys = system?.takeIf { now - systemReadAt < SYSTEM_RECHECK_MS } ?: readSystem().also {
            system = it
            systemReadAt = now
        }
        val acc = Provider.entries.associateWith { accountState(it) }
        val pc = pcState()
        val stepsIn = StepsInputs(sys, codes.any { it.test }, smsDenied)
        if (stepsIn != stepsInputs) {
            stepsInputs = stepsIn
            stepsCached = steps(sys, codes)
        }
        val steps = stepsCached
        renderStatus(acc, pc, steps, sys)
        renderSetup(steps)
        renderAccounts(acc)
        renderPc(pc)
        renderUpdates()
        if (codes.isEmpty()) renderSources(acc, pc, sys)
        scheduleTick(codes.isNotEmpty())
    }

    private fun scheduleTick(codeShown: Boolean) {
        main.removeCallbacks(tick)
        if (resumed) main.postDelayed(tick, nextTickMs(codeShown))
    }

    /**
     * Time until something on screen changes by itself. A shown code has a countdown and a drain bar that move
     * every second (the ages of earlier codes and their expiry are covered by the same tick). Without a code only
     * two deadlines remain: the PC stops counting as connected 90 s after its last answer, and permissions and
     * system settings are due to be read again. Everything else that changes (codes, the PC link coming back or
     * failing, mail errors, an expired sign-in) refreshes the screen through [onCodes].
     */
    private fun nextTickMs(codeShown: Boolean): Long {
        if (codeShown) return 1_000
        var delay = systemReadAt + SYSTEM_RECHECK_MS - SystemClock.uptimeMillis()
        if (pcConnectedUntil > 0) delay = minOf(delay, pcConnectedUntil - System.currentTimeMillis())
        return delay.coerceIn(1, SYSTEM_RECHECK_MS)
    }

    /**
     * Permissions and system settings, several of them binder calls into the system. They change in other screens
     * (settings, permission dialogs, the notification shade), after which the screen resumes or gets focus back and
     * reads them again; the periodic re-read only covers changes made while this window keeps its focus.
     */
    private fun readSystem(): SystemState {
        val sms = smsGranted()
        return SystemState(
            sms = sms,
            smsBlocked = !sms && smsBlocked(),
            notifications = Build.VERSION.SDK_INT < 33 ||
                checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED,
            battery = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName),
            autofill = getSystemService(AutofillManager::class.java)?.hasEnabledAutofillServices() == true,
        )
    }

    private fun accountState(p: Provider): AccountState = when {
        !Accounts.isSignedIn(this, p) -> AccountState.SIGNED_OUT
        Accounts.needsReauth(this, p) -> AccountState.EXPIRED
        SyncService.mailFailing(p) -> AccountState.ERROR
        else -> AccountState.WATCHING
    }

    private fun mailName(p: Provider) = getString(if (p == Provider.GOOGLE) R.string.mail_gmail else R.string.mail_outlook)

    private fun smsGranted() = checkSelfPermission(Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED

    /**
     * Asked before and the system would not show the dialog again ("don't ask again" or a restricted setting).
     * Before the first request the rationale is false too, which is why [Prefs.smsAsked] is needed.
     */
    private fun smsBlocked() =
        prefs.smsAsked && !smsGranted() && !shouldShowRequestPermissionRationale(Manifest.permission.RECEIVE_SMS)

    /** Header: one line that says whether Codehop is working, with an icon and words. */
    private fun renderStatus(acc: Map<Provider, AccountState>, pc: PcState, steps: List<Step>, sys: SystemState) {
        val expired = Provider.entries.firstOrNull { acc[it] == AccountState.EXPIRED }
        val left = steps.count { !it.optional && !it.done }
        val watching = Provider.entries.filter { acc[it] == AccountState.WATCHING }
        val inputs = HeaderInputs(expired, left, sys.sms && hasTelephony, watching, pc.connected)
        if (inputs == headerInputs) return
        headerInputs = inputs
        val sources = buildList {
            if (inputs.sms) add(getString(R.string.source_sms))
            for (p in watching) add(mailName(p))
            if (pc.connected) add(getString(R.string.source_pc))
        }
        when {
            expired != null -> setStatus(status, R.drawable.ic_warning, R.color.warning, getString(R.string.reauth_title, expired.label))
            left > 0 -> setStatus(status, R.drawable.ic_warning, R.color.warning, resources.getQuantityString(R.plurals.status_steps_left, left, left))
            sources.isEmpty() -> setStatus(status, R.drawable.ic_warning, R.color.warning, getString(R.string.status_no_source))
            else -> setStatus(status, R.drawable.ic_check, R.color.primary, getString(R.string.status_watching, sources.joinToString(", ")))
        }
    }

    // ------------------------------------------------ Codes

    private fun renderCodes(codes: List<Code>) {
        shownCodes = codes.map { "${it.id}:${it.used}" }
        val latest = codes.firstOrNull()
        heroShown = latest
        hero.visibility = if (latest != null) View.VISIBLE else View.GONE
        empty.visibility = if (latest == null) View.VISIBLE else View.GONE
        if (latest == null) {
            sourcesKey = ""
            sourcesInputs = null
        }
        if (latest != null) {
            heroService.text = latest.displayName
            heroCode.text = verbatim(Format.groupCode(latest.code), latest.code)
            val caution = latest.caution
            heroCaution.visibility = if (caution == null) View.GONE else View.VISIBLE
            heroCautionHint.visibility = heroCaution.visibility
            if (caution != null) {
                heroCaution.text = Notifier.cautionText(this, caution)
                setIcon(heroCaution, cautionIcon(caution), cautionColor(caution))
                // The hint lines up with the caution words; the icon grows with the font size
                val lp = heroCautionHint.layoutParams as ViewGroup.MarginLayoutParams
                lp.marginStart = (heroCaution.compoundDrawablesRelative[0]?.bounds?.width() ?: 0) + heroCaution.compoundDrawablePadding
                heroCautionHint.layoutParams = lp
                heroCautionHint.setText(if (caution == Caution.FINANCE) R.string.caution_hint_finance else R.string.caution_hint_sender)
            }
            // Used on another device (or here): greyed out, still copyable
            heroCode.alpha = if (latest.used) USED_ALPHA else 1f
            heroProgress.max = ((latest.expiresAt - latest.receivedAt) / 1000).toInt().coerceAtLeast(1)
            setCopyLabel(copied = false)
        }

        heroMetaText = ""
        earlier.removeAllViews()
        earlierRows.clear()
        val rest = codes.drop(1)
        earlierTitle.visibility = if (rest.isEmpty()) View.GONE else View.VISIBLE
        earlier.visibility = if (rest.isEmpty()) View.GONE else View.VISIBLE
        for (c in rest) {
            val row = layoutInflater.inflate(R.layout.item_code, earlier, false)
            row.findViewById<TextView>(R.id.code).apply {
                text = verbatim(Format.groupCode(c.code), c.code)
                if (c.used) alpha = USED_ALPHA
            }
            val caution = c.caution
            row.findViewById<TextView>(R.id.caution).apply {
                if (caution != null) {
                    text = Notifier.cautionText(this@MainActivity, caution)
                    setIcon(this, cautionIcon(caution), cautionColor(caution), 18)
                    visibility = View.VISIBLE
                }
            }
            row.setOnClickListener { v -> copy(c, v, fromHero = false) }
            earlier.addView(row)
            earlierRows += Row(c, row, row.findViewById(R.id.meta))
        }
        updateTimes()
    }

    /** Meta line of the latest code as last set. */
    private var heroMetaText = ""

    /**
     * Ages, the expiry countdown and the drain bar; called every second. Only the countdown changes every second;
     * the ages change once a minute and are set (and announced to accessibility services) only then.
     */
    private fun updateTimes() {
        val now = System.currentTimeMillis()
        heroShown?.let { c ->
            val meta = withUsed(c, getString(R.string.joined, c.sourceName, c.ageText(this, now)))
            if (meta != heroMetaText) {
                heroMetaText = meta
                heroMeta.text = meta
            }
            val left = ((c.expiresAt - now) / 1000).coerceAtLeast(0)
            heroProgress.progress = left.toInt()
            // "9:52" rather than "09:52"
            heroExpiry.text = getString(R.string.expires_in, DateUtils.formatElapsedTime(left).removePrefix("0"))
        }
        for (row in earlierRows) {
            val c = row.code
            val meta = withUsed(c, getString(R.string.joined, c.label, c.ageText(this, now)))
            if (meta == row.metaText) continue
            row.metaText = meta
            row.meta.text = meta
            val spoken = c.caution?.let { getString(R.string.joined, meta, Notifier.cautionText(this, it)) } ?: meta
            row.view.contentDescription = copyDescription(c, spoken)
        }
    }

    /** "SMS · 2 min ago · Used" for a code that was used on another device (or reported from here). */
    private fun withUsed(c: Code, meta: String) = if (c.used) getString(R.string.joined, meta, getString(R.string.code_used)) else meta

    /** "Copy code 123 456, Amazon · SMS · 2 min ago", with the digits marked so TalkBack reads them one by one. */
    private fun copyDescription(c: Code, meta: String): CharSequence {
        val grouped = Format.groupCode(c.code)
        val text = getString(R.string.a11y_copy_row, grouped, meta)
        val start = text.indexOf(grouped)
        return SpannableString(text).apply {
            if (start >= 0) setSpan(TtsSpan.VerbatimBuilder(c.code).build(), start, start + grouped.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    /** Shows [shown] but has TalkBack spell out [spoken] character by character. */
    private fun verbatim(shown: String, spoken: String): CharSequence = SpannableString(shown).apply {
        setSpan(TtsSpan.VerbatimBuilder(spoken).build(), 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }

    private fun copy(c: Code, v: View, fromHero: Boolean) {
        // Android 13+ confirms a copy itself (clipboard overlay), so the toast would only repeat it.
        // A code the paired PC knows is reported as used there.
        CodeRepo.copyByUser(this, c, silent = Build.VERSION.SDK_INT >= 33)
        v.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
        if (fromHero) {
            setCopyLabel(copied = true)
            main.removeCallbacks(resetCopyLabel)
            main.postDelayed(resetCopyLabel, 2_000)
        }
    }

    private fun setCopyLabel(copied: Boolean) {
        heroCopyLabel.text = getString(if (copied) R.string.copied_short else R.string.copy_code)
        setIcon(heroCopyLabel, if (copied) R.drawable.ic_check else R.drawable.ic_copy, R.color.on_primary, 18)
    }

    private fun cautionIcon(c: Caution) = if (c == Caution.SPAM) R.drawable.ic_error else R.drawable.ic_warning

    private fun cautionColor(c: Caution) = if (c == Caution.SPAM) R.color.error else R.color.warning

    /** Empty state: which sources are being watched right now, each with an icon and words for its state. */
    private fun renderSources(acc: Map<Provider, AccountState>, pc: PcState, sys: SystemState) {
        val emails = Provider.entries.map { if (acc[it] == AccountState.WATCHING) Accounts.email(this, it) else null }
        val inputs = SourcesInputs(acc, emails, pc, sys.sms)
        if (inputs == sourcesInputs && emptySources.childCount > 0) return
        sourcesInputs = inputs
        val lines = buildList {
            if (sys.sms && hasTelephony) add(Triple(getString(R.string.source_sms), R.drawable.ic_check, R.color.primary))
            for (p in Provider.entries) {
                val who = Accounts.email(this@MainActivity, p) ?: getString(R.string.acc_watching)
                when (acc[p]) {
                    AccountState.WATCHING -> add(Triple(getString(R.string.joined, mailName(p), who), R.drawable.ic_check, R.color.primary))
                    AccountState.ERROR ->
                        add(Triple(getString(R.string.joined, mailName(p), getString(R.string.acc_error)), R.drawable.ic_error, R.color.error))
                    else -> Unit
                }
            }
            if (prefs.configured) {
                val host = Uri.parse(prefs.url).host ?: prefs.url
                add(Triple(getString(R.string.joined, getString(R.string.source_pc), if (pc.connected) host else pc.text), pc.icon, pc.tint))
            }
        }
        val key = lines.joinToString("|") { "${it.first}:${it.second}" }
        if (key == sourcesKey && emptySources.childCount > 0) return
        sourcesKey = key
        emptySources.removeAllViews()
        if (lines.isEmpty()) {
            emptySourcesLabel.visibility = View.GONE
            emptySources.addView(line(getString(R.string.empty_none), null, R.color.warning).apply { setPadding(0, dp(12), 0, 0) })
            return
        }
        emptySourcesLabel.visibility = View.VISIBLE
        for ((text, icon, tint) in lines) emptySources.addView(line(text, icon, tint))
    }

    private fun line(text: String, @DrawableRes icon: Int?, @ColorRes tint: Int) =
        TextView(this, null, 0, R.style.Text_Body).apply {
            this.text = text
            setTextColor(getColor(R.color.on_surface))
            minHeight = dp(36)
            gravity = android.view.Gravity.CENTER_VERTICAL
            compoundDrawablePadding = dp(12)
            if (icon != null) setIcon(this, icon, tint, 20)
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        }

    // ------------------------------------------------ Setup checklist

    private fun steps(sys: SystemState, codes: List<Code>): List<Step> {
        val sms = sys.sms
        val notifOk = sys.notifications
        val batteryOk = sys.battery
        val autofillOk = sys.autofill
        return buildList {
            if (hasTelephony) {
                val blocked = sys.smsBlocked
                add(Step("sms", sms, false, R.string.check_sms, R.string.check_sms_reason, R.string.allow) {
                    // A blocked request would return at once without a dialog: go where it can be allowed
                    if (blocked) {
                        openAppInfo()
                    } else {
                        prefs.smsAsked = true
                        requestPermissions(arrayOf(Manifest.permission.RECEIVE_SMS), REQ_SMS)
                    }
                })
                // Apps installed as an APK on Android 13+ may have SMS as a "restricted setting": App info unlocks it.
                // Only after a denied request or when the permission is blocked, never before the first tap.
                if (!sms && (smsDenied || blocked)) {
                    add(Step("restricted", false, false, R.string.check_restricted, R.string.restricted_hint, R.string.app_info) { openAppInfo() })
                }
            }
            add(Step("notifications", notifOk, false, R.string.check_notifications, R.string.check_notifications_reason, R.string.allow) {
                if (notificationsRefused) {
                    open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
                } else if (Build.VERSION.SDK_INT >= 33) {
                    requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIFICATIONS)
                }
            })
            add(Step("battery", batteryOk, false, R.string.check_background, R.string.check_background_reason, R.string.configure) {
                @SuppressLint("BatteryLife")
                val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
                open(i)
            })
            add(Step("autofill", autofillOk, true, R.string.check_autofill, R.string.check_autofill_reason, R.string.enable) {
                open(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:$packageName")))
            })
            // Try the whole path without waiting for a real code: notification, clipboard, keyboard strip, tile
            val testShown = codes.any { it.test }
            add(
                Step(
                    "test", testShown, true, R.string.check_test, R.string.check_test_reason, R.string.send_test,
                    repeatable = true, doneText = R.string.check_test_sent,
                ) { CodeRepo.addTest(this@MainActivity) },
            )
        }
    }

    /**
     * While a required step is open, every step is shown. Once all required ones are done the card collapses to
     * "All set · N of N"; tapping it shows the steps again, including the optional keyboard suggestions.
     */
    private fun renderSetup(steps: List<Step>) {
        // The same list as last time (see [StepsInputs]) and the card neither opened nor closed: nothing to do
        if (steps === setupRendered && setupExpanded == setupRenderedExpanded) return
        setupRendered = steps
        setupRenderedExpanded = setupExpanded
        val required = steps.filter { !it.optional && it.id != "restricted" }
        val done = required.count { it.done }
        val allSet = done == required.size
        val key = steps.joinToString { "${it.id}=${it.done}" } + "|$allSet|$setupExpanded"
        if (key == setupKey) return
        setupKey = key

        if (allSet) {
            setupIcon.setImageResource(R.drawable.ic_check)
            setupIcon.imageTintList = getColorStateList(R.color.primary)
            setupText.text = getString(R.string.setup_all_set, done, required.size)
            setupChevron.visibility = View.VISIBLE
            setupSummary.isClickable = true
            setExpanded(setupSummary, setupChevron, setupExpanded)
        } else {
            setupIcon.setImageResource(R.drawable.ic_warning)
            setupIcon.imageTintList = getColorStateList(R.color.warning)
            setupText.text = getString(R.string.setup_progress, done, required.size)
            setupChevron.visibility = View.GONE
            setupSummary.isClickable = false
            setupSummary.stateDescription = null
        }

        setupItems.removeAllViews()
        val show = !allSet || setupExpanded
        setupItems.visibility = if (show) View.VISIBLE else View.GONE
        if (!show) return
        for (s in steps) {
            val row = layoutInflater.inflate(R.layout.item_check, setupItems, false)
            row.findViewById<ImageView>(R.id.icon).apply {
                setImageResource(if (s.done) R.drawable.ic_check else R.drawable.ic_todo)
                imageTintList = getColorStateList(if (s.done) R.color.primary else R.color.on_surface_variant)
            }
            row.findViewById<TextView>(R.id.title).setText(s.title)
            row.findViewById<TextView>(R.id.detail).setText(if (s.done) s.doneText else s.reason)
            row.findViewById<Button>(R.id.action).apply {
                visibility = if (s.done && !s.repeatable) View.GONE else View.VISIBLE
                setText(s.action)
                setOnClickListener { s.run() }
            }
            setupItems.addView(row)
        }
    }

    // ------------------------------------------------ Accounts

    private fun renderAccounts(acc: Map<Provider, AccountState>) {
        val emails = Provider.entries.associateWith { if (acc[it] == AccountState.SIGNED_OUT) null else Accounts.email(this, it) }
        val key = Provider.entries.map { Triple(acc[it], emails[it], Accounts.isConfigured(this, it)) }
        if (key == accountsKey) return
        accountsKey = key
        accounts.removeAllViews()
        for (p in Provider.entries) {
            val st = acc.getValue(p)
            val who = emails[p]
            val row = layoutInflater.inflate(R.layout.item_account, accounts, false)
            val (icon, tint, word) = when (st) {
                AccountState.WATCHING -> Triple(R.drawable.ic_check, R.color.primary, R.string.acc_watching)
                AccountState.EXPIRED -> Triple(R.drawable.ic_warning, R.color.warning, R.string.acc_expired)
                AccountState.ERROR -> Triple(R.drawable.ic_error, R.color.error, R.string.acc_error)
                AccountState.SIGNED_OUT -> Triple(R.drawable.ic_todo, R.color.on_surface_variant, R.string.acc_signed_out)
            }
            row.findViewById<ImageView>(R.id.icon).apply {
                setImageResource(icon)
                imageTintList = getColorStateList(tint)
            }
            row.findViewById<TextView>(R.id.title).text = mailName(p)
            row.findViewById<TextView>(R.id.state).text = who?.let { getString(R.string.joined, getString(word), it) } ?: getString(word)
            if (p == Provider.GOOGLE && st == AccountState.SIGNED_OUT) {
                row.findViewById<TextView>(R.id.hint).apply {
                    setText(R.string.google_unverified_hint)
                    visibility = View.VISIBLE
                }
            }
            val primary = row.findViewById<Button>(R.id.primary)
            val secondary = row.findViewById<Button>(R.id.secondary)
            when (st) {
                AccountState.SIGNED_OUT -> primary.text = getString(R.string.signin_with, p.label)
                // Sign-in expired or revoked: polling for this account is paused until the user signs in again
                AccountState.EXPIRED -> primary.setText(R.string.sign_in_again)
                else -> Unit
            }
            if (st == AccountState.SIGNED_OUT || st == AccountState.EXPIRED) {
                primary.visibility = View.VISIBLE
                primary.setOnClickListener { signIn(p) }
            }
            if (st != AccountState.SIGNED_OUT) {
                secondary.visibility = View.VISIBLE
                secondary.setText(R.string.sign_out)
                secondary.setOnClickListener {
                    Accounts.signOut(this, p)
                    SyncService.wake()
                    if (p == Provider.MICROSOFT) toast(getString(R.string.signed_out_microsoft))
                    refresh()
                }
            }
            accounts.addView(row)
        }
    }

    private fun signIn(p: Provider) {
        if (!Accounts.isConfigured(this, p)) toast(getString(R.string.not_configured, p.label)) else Accounts.signIn(this, p)
    }

    // ------------------------------------------------ PC connection (Advanced)

    /** Last answer and error of the PC come from memory ([PcLink]); the texts are built only when they change. */
    private fun pcState(): PcState {
        val last = PcLink.lastSync(this)
        val url = prefs.url
        val inputs = PcInputs(prefs.configured, url, PcLink.lastError(this), pcConnected(last, System.currentTimeMillis()))
        val state = pcCached?.takeIf { inputs == pcInputs } ?: when {
            !inputs.configured -> PcState(R.drawable.ic_todo, R.color.on_surface_variant, getString(R.string.status_unpaired), false)
            inputs.error.isNotEmpty() -> PcState(R.drawable.ic_error, R.color.error, getString(R.string.status_error, inputs.error), false)
            inputs.connected -> PcState(R.drawable.ic_check, R.color.primary, getString(R.string.status_connected, url), true)
            else -> PcState(R.drawable.ic_warning, R.color.warning, getString(R.string.status_connecting, url), false)
        }.also {
            pcInputs = inputs
            pcCached = it
        }
        // A later answer moves this on; the tick looks again at this time (see [nextTickMs])
        pcConnectedUntil = if (state.connected) pcConnectedUntil(last) else 0L
        return state
    }

    private fun renderPc(pc: PcState) {
        if (pc === pcShown) return
        pcShown = pc
        if (pcStatus.text.toString() == pc.text) return
        setStatus(pcStatus, pc.icon, pc.tint, pc.text)
        advancedSummary.text = pc.text
    }

    // ---------------------------------------------------------------- Helpers

    private fun setStatus(tv: TextView, @DrawableRes icon: Int, @ColorRes tint: Int, text: String) {
        if (tv.text.toString() == text) return
        tv.text = text
        setIcon(tv, icon, tint, 20)
    }

    /** Puts a tinted icon at the start of [tv]. Framework getDrawable: vector drawables are native from API 21. */
    @SuppressLint("UseCompatLoadingForDrawables")
    private fun setIcon(tv: TextView, @DrawableRes icon: Int, @ColorRes tint: Int, sizeDp: Int = 20) {
        val d = getDrawable(icon)?.mutate() ?: return
        // Grows with the font size, so the icon stays as prominent as its words at large text sizes
        val px = maxOf(dp(sizeDp), (tv.textSize * 1.2f).toInt())
        d.setBounds(0, 0, px, px)
        d.setTint(getColor(tint))
        tv.setCompoundDrawablesRelative(d, null, null, null)
    }

    private fun setExpanded(toggle: View, chevron: ImageView, expanded: Boolean) {
        chevron.rotation = if (expanded) 180f else 0f
        toggle.stateDescription = getString(if (expanded) R.string.state_expanded else R.string.state_collapsed)
    }

    /** TalkBack announces [v] as a button although it is a layout. */
    private fun announceAsButton(v: View) {
        v.accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
    }

    private fun openAppInfo() = open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))

    /** Opens a system screen; if a device lacks it, App info is the place where everything can be set. */
    private fun open(i: Intent) {
        try {
            startActivity(i)
        } catch (_: ActivityNotFoundException) {
            if (i.action != Settings.ACTION_APPLICATION_DETAILS_SETTINGS) openAppInfo()
        }
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()

    private companion object {
        const val REQ_SMS = 1
        const val REQ_NOTIFICATIONS = 2
        const val STATE_ADVANCED = "advancedOpen"
        const val STATE_SETUP = "setupOpen"
        const val STATE_SMS_DENIED = "smsDenied"

        /**
         * Alpha of a used code: visibly greyed out, but still at least 3:1 against the hero and the card in light and
         * dark mode (WCAG AA for large text); Material's 0.38 disabled emphasis fell to about 2:1 there.
         */
        const val USED_ALPHA = 0.6f

        /**
         * How often permissions and system settings are read again while the window keeps its focus. Changes made in
         * other screens are read at once when this one resumes or gets its focus back.
         */
        const val SYSTEM_RECHECK_MS = 30_000L

        /** Startup and resume work that must not hold up the first frame; its thread ends when idle. */
        val background = ThreadPoolExecutor(0, 1, 10, TimeUnit.SECONDS, LinkedBlockingQueue())
    }
}
