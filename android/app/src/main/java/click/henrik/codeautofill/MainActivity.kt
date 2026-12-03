package click.henrik.codeautofill

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.autofill.AutofillManager
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import java.util.Date

class MainActivity : Activity() {
    private lateinit var prefs: Prefs
    private lateinit var status: TextView
    private lateinit var codesBox: LinearLayout
    private lateinit var checks: LinearLayout
    private lateinit var urlField: EditText
    private lateinit var tokenField: EditText
    private val onCodes: () -> Unit = { runOnUiThread { renderCodes() } }
    private val fmt by lazy { android.text.format.DateFormat.getTimeFormat(this) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = Prefs(this)
        Notifier.channels(this)
        buildUi()
        handlePairing(intent)
        if (prefs.configured) SyncService.start(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handlePairing(intent)
    }

    override fun onResume() {
        super.onResume()
        CodeRepo.listen(onCodes)
        render()
    }

    override fun onPause() {
        CodeRepo.unlisten(onCodes)
        super.onPause()
    }

    /** codeautofill://pair?url=http://192.168.x.x:47823&token=… (vom PC per adb geschickt) */
    private fun handlePairing(intent: Intent?) {
        val uri = intent?.data ?: return
        if (uri.scheme != "codeautofill" || uri.host != "pair") return
        val url = uri.getQueryParameter("url").orEmpty()
        val token = uri.getQueryParameter("token").orEmpty()
        if (!url.startsWith("http") || token.length < 16) {
            toast(getString(R.string.pair_invalid))
            return
        }
        prefs.url = url
        prefs.token = token
        urlField.setText(prefs.url)
        tokenField.setText(prefs.token)
        SyncService.start(this)
        toast(getString(R.string.paired))
        render()
    }

    // ---------------------------------------------------------------- Oberfläche

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun text(s: String, size: Float = 15f, bold: Boolean = false) = TextView(this).apply {
        text = s
        textSize = size
        if (bold) setTypeface(typeface, Typeface.BOLD)
        setPadding(0, dp(6), 0, dp(6))
    }

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { onClick() }
    }

    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(24), dp(20), dp(24))
        }
        root.addView(text(getString(R.string.app_name), 26f, bold = true))
        root.addView(text(getString(R.string.tagline), 14f))

        status = text("", 14f)
        root.addView(status)

        root.addView(text(getString(R.string.section_codes), 18f, bold = true))
        codesBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(codesBox)

        root.addView(text(getString(R.string.section_setup), 18f, bold = true))
        checks = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(checks)

        root.addView(Switch(this).apply {
            text = getString(R.string.clipboard_switch)
            isChecked = prefs.clipboard
            setPadding(0, dp(10), 0, dp(10))
            setOnCheckedChangeListener { _, v -> prefs.clipboard = v }
        })

        root.addView(text(getString(R.string.section_connection), 18f, bold = true))
        root.addView(text(getString(R.string.connection_hint), 13f))
        urlField = EditText(this).apply {
            hint = "http://192.168.178.x:47823"
            inputType = InputType.TYPE_TEXT_VARIATION_URI
            setText(prefs.url)
        }
        tokenField = EditText(this).apply {
            hint = getString(R.string.token_hint)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setText(prefs.token)
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        root.addView(urlField)
        root.addView(tokenField)
        root.addView(button(getString(R.string.save_connect)) {
            prefs.url = urlField.text.toString()
            prefs.token = tokenField.text.toString()
            if (prefs.configured) SyncService.start(this)
            toast(getString(R.string.saved))
            render()
        })

        setContentView(ScrollView(this).apply { addView(root) })
    }

    private fun render() {
        val last = prefs.lastSync
        status.text = when {
            !prefs.configured -> getString(R.string.status_unpaired)
            prefs.lastError.isNotEmpty() -> getString(R.string.status_error, prefs.lastError)
            last > 0 && System.currentTimeMillis() - last < 90_000 -> getString(R.string.status_connected, prefs.url)
            else -> getString(R.string.status_connecting, prefs.url)
        }
        renderChecks()
        renderCodes()
    }

    private fun renderChecks() {
        checks.removeAllViews()
        val smsOk = checkSelfPermission(Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
        val notifOk = Build.VERSION.SDK_INT < 33 ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        val batteryOk = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
        val afm = getSystemService(AutofillManager::class.java)
        val autofillOk = afm?.hasEnabledAutofillServices() == true

        fun row(ok: Boolean, label: String, action: String, onClick: () -> Unit) {
            checks.addView(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(text((if (ok) "✅ " else "⬜ ") + label, 14f), LinearLayout.LayoutParams(0, -2, 1f))
                if (!ok) addView(button(action, onClick))
            })
        }
        row(smsOk, getString(R.string.check_sms), getString(R.string.allow)) {
            requestPermissions(arrayOf(Manifest.permission.RECEIVE_SMS), 1)
            // Android 13+: Bei per APK installierten Apps ist SMS evtl. "eingeschränkt" -> App-Info öffnen
            if (shouldShowRequestPermissionRationale(Manifest.permission.RECEIVE_SMS).not()) {
                toast(getString(R.string.restricted_hint))
            }
        }
        row(notifOk, getString(R.string.check_notifications), getString(R.string.allow)) {
            if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }
        row(batteryOk, getString(R.string.check_background), getString(R.string.configure)) {
            @SuppressLint("BatteryLife")
            val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
            startActivity(i)
        }
        row(autofillOk, getString(R.string.check_autofill), getString(R.string.enable)) {
            startActivity(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:$packageName")))
        }
    }

    private fun renderCodes() {
        codesBox.removeAllViews()
        val list = CodeRepo.recent()
        if (list.isEmpty()) {
            codesBox.addView(text(getString(R.string.no_codes), 14f))
            return
        }
        for (c in list) {
            codesBox.addView(LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(10), dp(12), dp(10))
                isClickable = true
                setOnClickListener { CodeRepo.copy(this@MainActivity, c.code) }
                addView(TextView(this@MainActivity).apply {
                    text = c.code
                    textSize = 24f
                    letterSpacing = 0.08f
                    typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
                })
                addView(TextView(this@MainActivity).apply {
                    text = getString(R.string.code_meta, c.label, fmt.format(Date(c.receivedAt)))
                    textSize = 13f
                    alpha = 0.7f
                })
            })
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        render()
    }

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()
}
