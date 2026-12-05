package booking.model;

/** A table of the restaurant. */
public record Table(int number, int seats) {}

/** A record with no components. */
record Nothing() {}

/** A record with a comment inside its body. */
record Named(String label) { /* nothing yet */ }
