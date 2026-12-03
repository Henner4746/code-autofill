package click.henrik.codeautofill

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTest {
    private val token = "abcdefghijklmnop0123"

    @Test
    fun acceptsLocalPrivateAndTailscaleHosts() {
        val allowed = listOf(
            "http://localhost:47823",
            "http://LOCALHOST:47823/",
            "http://127.0.0.1:47823",
            "http://127.255.1.9",
            "http://10.0.0.5:47823",
            "http://10.255.255.255",
            "http://172.16.0.1:47823",
            "http://172.31.255.254",
            "http://192.168.178.20:47823",
            "https://192.168.0.1",
            "http://100.64.0.1:47823",
            "http://100.127.255.255",
            "http://my-pc.tail1234.ts.net:47823",
            "https://desktop.ts.net",
            "http://my-pc.local:47823",
            "http://my-pc.local.:47823",
        )
        for (url in allowed) assertTrue(url, Pairing.isAllowedHost(url))
    }

    @Test
    fun rejectsPublicHostsAndIps() {
        val rejected = listOf(
            "http://evil.com:47823",
            "https://example.org",
            "http://8.8.8.8",
            "http://1.1.1.1:47823",
            "http://172.15.0.1",
            "http://172.32.0.1",
            "http://192.169.0.1",
            "http://100.63.255.255",
            "http://100.128.0.1",
            "http://11.0.0.1",
            "http://ts.net",
            "http://evil.ts.net.evil.com",
            "http://local",
            "http://localhost.evil.com",
            "http://192.168.1.2.nip.io",
            "http://[::1]:47823",
        )
        for (url in rejected) assertFalse(url, Pairing.isAllowedHost(url))
    }

    @Test
    fun rejectsUserinfoTricks() {
        assertFalse(Pairing.isAllowedHost("http://192.168.1.2@evil.com"))
        assertFalse(Pairing.isAllowedHost("http://192.168.1.2:47823@evil.com:47823"))
        assertFalse(Pairing.isAllowedHost("http://user:pass@192.168.1.2:47823"))
        assertFalse(Pairing.isAllowedHost("http://evil.com\\@192.168.1.2"))
        assertFalse(Pairing.isAllowedHost("http://evil.com#@192.168.1.2"))
        assertFalse(Pairing.isAllowedHost("http://evil.com?@192.168.1.2"))
    }

    @Test
    fun rejectsOctalAndOddIpForms() {
        assertFalse(Pairing.isAllowedHost("http://0177.0.0.1"))
        assertFalse(Pairing.isAllowedHost("http://010.0.0.1"))
        assertFalse(Pairing.isAllowedHost("http://192.168.1"))
        assertFalse(Pairing.isAllowedHost("http://192.168.1.256"))
        assertFalse(Pairing.isAllowedHost("http://2130706433"))
    }

    @Test
    fun rejectsNonHttpSchemesAndGarbage() {
        val rejected = listOf(
            "ftp://192.168.1.2",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "intent://192.168.1.2",
            "content://192.168.1.2",
            "codeautofill://pair",
            "192.168.1.2:47823",
            "//192.168.1.2",
            "",
            "   ",
            "http://",
            "http:// 192.168.1.2",
            "http://192.168.1.2:47823/\npath",
        )
        for (url in rejected) assertFalse("'$url'", Pairing.isAllowedHost(url))
    }

    @Test
    fun checkAcceptsValidPairing() {
        val r = Pairing.check("http://192.168.178.20:47823/", token)
        assertEquals(Pairing.Check.Ok("http://192.168.178.20:47823", token, "192.168.178.20:47823"), r)
    }

    @Test
    fun checkRejectsShortToken() {
        val r = Pairing.check("http://192.168.178.20:47823", "short-token-123")
        assertEquals(Pairing.Check.Rejected(Pairing.Reason.BAD_TOKEN, "192.168.178.20:47823"), r)
        assertTrue(Pairing.check("http://192.168.178.20:47823", "x".repeat(16)) is Pairing.Check.Ok)
        assertFalse(Pairing.tokenOk("abcdefgh ijklmnopq"))
        assertFalse(Pairing.tokenOk(""))
    }

    @Test
    fun checkRejectsPublicHostWithDisplayName() {
        val r = Pairing.check("https://evil.com:8443", token)
        assertEquals(Pairing.Check.Rejected(Pairing.Reason.HOST_NOT_ALLOWED, "evil.com:8443"), r)
    }

    @Test
    fun checkRejectsUserinfoAsBadUrl() {
        val r = Pairing.check("http://192.168.1.2@evil.com", token)
        assertTrue(r is Pairing.Check.Rejected)
        assertFalse(r is Pairing.Check.Rejected && r.display?.startsWith("192.168") == true)
    }

    @Test
    fun checkRejectsQueryAndFragment() {
        assertTrue(Pairing.check("http://192.168.1.2:47823/?x=1", token) is Pairing.Check.Rejected)
        assertTrue(Pairing.check("http://192.168.1.2:47823/#x", token) is Pairing.Check.Rejected)
    }

    @Test
    fun checkRejectsNonHttpScheme() {
        assertEquals(Pairing.Check.Rejected(Pairing.Reason.BAD_URL, null), Pairing.check("ftp://192.168.1.2", token))
    }

    @Test
    fun ipv4ParserIsStrict() {
        assertEquals(listOf(192, 168, 0, 1), Pairing.ipv4("192.168.0.1")?.toList())
        assertEquals(null, Pairing.ipv4("192.168.0.01"))
        assertEquals(null, Pairing.ipv4("192.168.0.-1"))
        assertEquals(null, Pairing.ipv4("1.2.3.4.5"))
    }
}
