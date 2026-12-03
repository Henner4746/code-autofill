package click.henrik.codeautofill

import android.app.PendingIntent
import android.app.assist.AssistStructure
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.CancellationSignal
import android.service.autofill.AutofillService
import android.service.autofill.Dataset
import android.service.autofill.FillCallback
import android.service.autofill.FillRequest
import android.service.autofill.FillResponse
import android.service.autofill.InlinePresentation
import android.service.autofill.SaveCallback
import android.service.autofill.SaveRequest
import android.view.View
import android.view.autofill.AutofillId
import android.view.autofill.AutofillValue
import android.widget.RemoteViews
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.v1.InlineSuggestionUi

/**
 * Optionaler Android-Autofill-Dienst: Frische Codes erscheinen als Vorschlag direkt in der Leiste
 * über der Tastatur (Gboard & Co. unterstützen Inline-Vorschläge seit Android 11).
 * Aktivieren: Einstellungen > System > Sprachen & Eingabe > Autofill-Dienst > Code Autofill.
 */
class CodeAutofillService : AutofillService() {

    private val otpHints = listOf("otp", "one-time-code", "smsotpcode", "2fa", "code", "verification", "pin", "tan")

    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        val codes = CodeRepo.fresh()
        val structure = request.fillContexts.lastOrNull()?.structure
        val target = structure?.let { findTarget(it) }
        if (codes.isEmpty() || target == null) {
            callback.onSuccess(null)
            return
        }

        val inline = request.inlineSuggestionsRequest
        val max = minOf(3, codes.size, inline?.maxSuggestionCount ?: 3)
        val response = FillResponse.Builder()
        codes.take(max).forEachIndexed { i, c ->
            val menu = RemoteViews(packageName, android.R.layout.simple_list_item_1).apply {
                setTextViewText(android.R.id.text1, "${c.code}  ·  ${c.label}")
            }
            val inlinePresentation = inline?.inlinePresentationSpecs?.let { specs ->
                val spec = specs[minOf(i, specs.size - 1)]
                if (!UiVersions.getVersions(spec.style).contains(UiVersions.INLINE_UI_VERSION_1)) return@let null
                val attribution = PendingIntent.getActivity(
                    this, i, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
                )
                val content = InlineSuggestionUi.newContentBuilder(attribution)
                    .setTitle(c.code)
                    .setSubtitle(c.service ?: c.label)
                    .setStartIcon(Icon.createWithResource(this, R.drawable.ic_launcher))
                    .build()
                InlinePresentation(content.slice, spec, false)
            }
            @Suppress("DEPRECATION")
            val ds = Dataset.Builder(menu).apply {
                if (inlinePresentation != null) setValue(target, AutofillValue.forText(c.code), menu, inlinePresentation)
                else setValue(target, AutofillValue.forText(c.code), menu)
            }.build()
            response.addDataset(ds)
        }
        callback.onSuccess(response.build())
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) = callback.onSuccess()

    /** Fokussiertes Textfeld finden; sonst ein Feld, das nach Code-Eingabe aussieht. */
    private fun findTarget(structure: AssistStructure): AutofillId? {
        var focused: AutofillId? = null
        var hinted: AutofillId? = null
        fun visit(n: AssistStructure.ViewNode) {
            val id = n.autofillId
            if (id != null && n.autofillType == View.AUTOFILL_TYPE_TEXT) {
                if (n.isFocused && focused == null) focused = id
                val hints = (n.autofillHints?.joinToString(" ") ?: "") + " " + (n.idEntry ?: "") + " " + (n.hint ?: "") +
                    " " + (n.htmlInfo?.attributes?.joinToString(" ") { "${it.first}=${it.second}" } ?: "")
                if (hinted == null && otpHints.any { hints.lowercase().contains(it) }) hinted = id
            }
            for (i in 0 until n.childCount) visit(n.getChildAt(i))
        }
        for (w in 0 until structure.windowNodeCount) visit(structure.getWindowNodeAt(w).rootViewNode)
        return focused ?: hinted
    }
}
