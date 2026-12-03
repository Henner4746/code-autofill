package click.henrik.codeautofill

import org.junit.Assert.assertEquals
import org.junit.Test

/** Dieselben Fälle wie companion/test/extract.test.js – beide Erkennungen müssen gleich arbeiten. */
class ExtractTest {
    private val cases = listOf(
        "G-482913 ist dein Google-Bestätigungscode." to "482913",
        "Ihr Microsoft-Sicherheitscode lautet 8312" to "8312",
        "Verwende den Code 274615, um dein Microsoft-Konto zu bestätigen." to "274615",
        "Your verification code is 739 204. Do not share it." to "739204",
        "123456 is your Instagram code. Don't share it." to "123456",
        "Dein WhatsApp-Code: 482-193\nTeile diesen Code nicht" to "482193",
        "Your Amazon OTP is 556677. Valid for 10 minutes.\n\n@amazon.de #556677" to "556677",
        "Sicherheitscode\n\nBitte verwenden Sie den folgenden Sicherheitscode für das Microsoft-Konto he*****@outlook.de.\n\nSicherheitscode: 4819263\n\nWenn Sie diesen Code nicht angefordert haben ...\n© 2026 Microsoft" to "4819263",
        "Dein Anmeldecode für Discord lautet: 905321. Bestellnummer 4455667788" to "905321",
        "Bestellung 302-1234567-1234567 wurde versandt. Betrag 49,99 €" to null,
        "Hallo, wir sehen uns um 18:30 am Bahnhof, Gleis 12." to null,
        "Your Steam Guard code: 4FK9B" to "4FK9B",
        "Ihre mTAN für die Überweisung von 250,00 EUR an DE89 3704 0044 0532 0130 00 lautet 718293" to "718293",
    )

    @Test
    fun sameResultsAsCompanion() {
        for ((text, expected) in cases) {
            assertEquals(text.take(50), expected, Extract.find(text)?.code)
        }
    }

    @Test
    fun webOtpOrigin() {
        val r = Extract.find("Code 112233\n\n@login.example.co.uk #112233")!!
        assertEquals("login.example.co.uk", r.originDomain)
        assertEquals("112233", r.code)
    }
}
