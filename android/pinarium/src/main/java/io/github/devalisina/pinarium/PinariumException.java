package io.github.devalisina.pinarium;

/** An operation rejected by the native simulation library. */
public final class PinariumException extends RuntimeException {
    public PinariumException(String message) {
        super(message);
    }
}
