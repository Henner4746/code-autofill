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
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : Activity() {
    private lateinit var prefs: Prefs
    private lateinit var status: TextView
    private lateinit var codesBox: LinearLayout
    private lateinit var checks: LinearLayout
    private lateinit var urlField: EditText
    private lateinit var tokenField: EditText
    private val onCodes: () -> Unit = { runOnUiThread { renderCodes() } }
    private val fmt = SimpleDateFormat("HH:mm:ss", Locale.GERMANY)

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
            toast("Kopplungsdaten ungültig")
            return
        }
        prefs.url = url
        prefs.token = token
        urlField.setText(prefs.url)
        tokenField.setText(prefs.token)
        SyncService.start(this)
        toast("Mit dem PC gekoppelt ✓")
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

    @SuppressLint("SetTextI18n")
    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(24), dp(20), dp(24))
        }
        root.addView(text("Code Autofill", 26f, bold = true))
        root.addView(text("Codes aus SMS, Gmail und Outlook – in der Leiste über der Tastatur und automatisch im Chrome am PC.", 14f))

        status = text("", 14f)
        root.addView(status)

        root.addView(text("Neue Codes", 18f, bold = true))
        codesBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(codesBox)

        root.addView(text("Einrichtung", 18f, bold = true))
        checks = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(checks)

        root.addView(Switch(this).apply {
            text = "Neue Codes in die Zwischenablage legen (Gboard zeigt sie dann über der Tastatur)"
            isChecked = prefs.clipboard
            setPadding(0, dp(10), 0, dp(10))
            setOnCheckedChangeListener { _, v -> prefs.clipboard = v }
        })

        root.addView(text("Verbindung zum PC", 18f, bold = true))
        root.addView(text("Am PC: npm run setup -- phone (koppelt automatisch per USB) – oder hier eintragen:", 13f))
        urlField = EditText(this).apply {
            hint = "http://192.168.178.x:47823"
            inputType = InputType.TYPE_TEXT_VARIATION_URI
            setText(prefs.url)
        }
        tokenField = EditText(this).apply {
            hint = "Handy-Token"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setText(prefs.token)
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        root.addView(urlField)
        root.addView(tokenField)
        root.addView(button("Speichern & verbinden") {
            prefs.url = urlField.text.toString()
            prefs.token = tokenField.text.toString()
            if (prefs.configured) SyncService.start(this)
            toast("Gespeichert")
            render()
        })

        setContentView(ScrollView(this).apply { addView(root) })
    }

    private fun render() {
        val last = prefs.lastSync
        status.text = when {
            !prefs.configured -> "⚪ Noch nicht mit dem PC gekoppelt"
            prefs.lastError.isNotEmpty() -> "🔴 ${prefs.lastError}"
            last > 0 && System.currentTimeMillis() - last < 90_000 -> "🟢 Verbunden mit ${prefs.url}"
            else -> "🟡 Verbinde mit ${prefs.url} …"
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
        row(smsOk, "SMS empfangen", "Erlauben") {
            requestPermissions(arrayOf(Manifest.permission.RECEIVE_SMS), 1)
            // Android 13+: Bei per APK installierten Apps ist SMS evtl. "eingeschränkt" -> App-Info öffnen
            if (shouldShowRequestPermissionRationale(Manifest.permission.RECEIVE_SMS).not()) {
                toast("Falls ausgegraut: App-Info > ⋮ > Eingeschränkte Einstellungen zulassen")
            }
        }
        row(notifOk, "Benachrichtigungen", "Erlauben") {
            if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }
        row(batteryOk, "Im Hintergrund aktiv bleiben", "Einstellen") {
            @SuppressLint("BatteryLife")
            val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
            startActivity(i)
        }
        row(autofillOk, "Vorschläge direkt in der Tastaturleiste (optional, ersetzt anderen Autofill-Dienst)", "Aktivieren") {
            startActivity(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:$packageName")))
        }
    }

    private fun renderCodes() {
        codesBox.removeAllViews()
        val list = CodeRepo.recent()
        if (list.isEmpty()) {
            codesBox.addView(text("Keine Codes der letzten 10 Minuten.", 14f))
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
                    text = "${c.label} · ${fmt.format(Date(c.receivedAt))} · antippen zum Kopieren"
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
