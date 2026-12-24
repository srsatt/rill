/** @type {import('tailwindcss').Config} */
module.exports = {
  darkMode: ["variant", [".dark &", '[data-kb-theme="dark"] &']],
  content: ["./src/**/*.{ts,tsx}"],
  prefix: "",
  theme: {
    container: {
      center: true,
      padding: "2rem",
      screens: {
        "2xl": "1400px"
      }
    },
    extend: {
      colors: {
        border: "hsl(var(--rill-border))",
        input: "hsl(var(--rill-input))",
        ring: "hsl(var(--rill-ring))",
        background: "hsl(var(--rill-background))",
        foreground: "hsl(var(--rill-foreground))",
        primary: {
          DEFAULT: "hsl(var(--rill-primary))",
          foreground: "hsl(var(--rill-primary-foreground))"
        },
        secondary: {
          DEFAULT: "hsl(var(--rill-secondary))",
          foreground: "hsl(var(--rill-secondary-foreground))"
        },
        destructive: {
          DEFAULT: "hsl(var(--rill-destructive))",
          foreground: "hsl(var(--rill-destructive-foreground))"
        },
        info: {
          DEFAULT: "hsl(var(--rill-info))",
          foreground: "hsl(var(--rill-info-foreground))"
        },
        success: {
          DEFAULT: "hsl(var(--rill-success))",
          foreground: "hsl(var(--rill-success-foreground))"
        },
        warning: {
          DEFAULT: "hsl(var(--rill-warning))",
          foreground: "hsl(var(--rill-warning-foreground))"
        },
        error: {
          DEFAULT: "hsl(var(--rill-error))",
          foreground: "hsl(var(--rill-error-foreground))"
        },
        muted: {
          DEFAULT: "hsl(var(--rill-muted))",
          foreground: "hsl(var(--rill-muted-foreground))"
        },
        accent: {
          DEFAULT: "hsl(var(--rill-accent))",
          foreground: "hsl(var(--rill-accent-foreground))"
        },
        popover: {
          DEFAULT: "hsl(var(--rill-popover))",
          foreground: "hsl(var(--rill-popover-foreground))"
        },
        card: {
          DEFAULT: "hsl(var(--rill-card))",
          foreground: "hsl(var(--rill-card-foreground))"
        }
      },
      borderRadius: {
        xl: "calc(var(--rill-radius) + 4px)",
        lg: "var(--rill-radius)",
        md: "calc(var(--rill-radius) - 2px)",
        sm: "calc(var(--rill-radius) - 4px)"
      },
      keyframes: {
        "accordion-down": {
          from: { height: 0 },
          to: { height: "var(--kb-accordion-content-height)" }
        },
        "accordion-up": {
          from: { height: "var(--kb-accordion-content-height)" },
          to: { height: 0 }
        },
        "content-show": {
          from: { opacity: 0, transform: "scale(0.96)" },
          to: { opacity: 1, transform: "scale(1)" }
        },
        "content-hide": {
          from: { opacity: 1, transform: "scale(1)" },
          to: { opacity: 0, transform: "scale(0.96)" }
        },
        "caret-blink": {
          "0%,70%,100%": { opacity: "1" },
          "20%,50%": { opacity: "0" }
        }
      },
      animation: {
        "accordion-down": "accordion-down 0.2s ease-out",
        "accordion-up": "accordion-up 0.2s ease-out",
        "content-show": "content-show 0.2s ease-out",
        "content-hide": "content-hide 0.2s ease-out",
        "caret-blink": "caret-blink 1.25s ease-out infinite"
      }
    }
  },
  plugins: []
}
