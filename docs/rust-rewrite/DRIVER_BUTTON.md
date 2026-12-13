# Push button

The [PC12 pin map row](PINMAP_AC-M6-B01.md#3-pin-table-lqfp64-pin-name-order)
confirms a polled input with no internal pull [C]. Active low is inferred [V];
the physical button is not yet identified.

The thread-mode task samples PC12 every 10 ms, with a delay after each sample
so a late wake-up does not produce a burst of samples. A state is accepted
only after all samples since the first differing sample agree for the debounce
interval. A sample matching the old state cancels the candidate.

The first debounced state is adopted silently. A button held at startup produces
no long press and no short press on release. For a subsequent press, the long
press interval starts when the pressed state finishes debouncing. A long press
is reported once while held; otherwise a short press is reported on debounced
release.

There is no local action: the stock response is not established. Presses are
reported to the host, with bounded queues and at-most-once delivery as described
in [LINK_SERVICE.md](LINK_SERVICE.md). A full task channel drops a press.

The 30 ms debounce and 1500 ms long press thresholds are simulation placeholders
pending WP-0.4. Active-low polarity is inferred and also needs validation.

Bench questions:

- What is the electrical polarity?
- Which physical button is connected to PC12?
- What does stock firmware do with a press held during startup? The pin map
  records up to 25 samples at 200 ms intervals during startup.
