// ===== HTTP-dates (RFC 9110 5.6.7) =====

// An instant as an IMF-fixdate (Sun, 06 Nov 1994 08:49:37 GMT); the fraction of the second is
// dropped.
function HttpDateOf(const Instant: TInstant): string;

// An HTTP-date in any of its three forms (IMF-fixdate, the obsolete RFC 850 form and the asctime
// form) as seconds since the UNIX epoch.
function TryParseHttpDate(const Text: string; out Value: Int64): Boolean;
