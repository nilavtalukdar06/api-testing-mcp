import { ArrowRight } from "lucide-react";
import type { ReactNode } from "react";
import { Link } from "react-router";
import { RustIcon } from "~/components/brand-icons";
import { ClientMarquee } from "~/components/home/client-marquee";
import { Features } from "~/components/home/features";
import { InstallBox } from "~/components/home/install-box";
import {
  FailureExample,
  Footer,
  HowItWorks,
  Integrations,
  Session,
} from "~/components/home/sections";
import {
  HeroButtons,
  SectionHeading,
  SplitLayout,
} from "~/components/split-layout";
import { pageMeta } from "~/lib/meta";
import { site } from "~/lib/site";

export const meta = () =>
  pageMeta(
    `${site.name}: let your coding agent test your backend`,
    site.description,
  );

function Hero() {
  return (
    <>
      <Link
        to="/docs/project/changelog"
        className="group inline-flex h-7 items-center rounded-full bg-[#ececec]/85 pr-2.5 pl-2.75 text-sm font-light backdrop-blur-sm dark:bg-[#232323]/85"
      >
        <RustIcon className="mr-1.75 size-3" />
        Announcement
        <span className="mx-1 font-medium">|</span>
        <span className="font-medium">Now a single Rust binary</span>
        <ArrowRight
          aria-hidden
          className="ml-2 size-3 text-foreground/60 transition-transform group-hover:translate-x-0.5"
        />
      </Link>
      <h1 className="mt-3.5 mb-5.5 text-[28px]/9 tracking-tight text-foreground/90 sm:text-4xl/[45px]">
        Let your coding agent
        <br />
        test your backend API
      </h1>
      <HeroButtons
        primary={{ title: "Get Started", to: "/docs/installation" }}
        secondary={{ title: "Tools", to: "/tools" }}
      />
    </>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-16">
      <SectionHeading>{title}</SectionHeading>
      <div className="mt-5">{children}</div>
    </section>
  );
}

export default function Home() {
  return (
    <SplitLayout hero={<Hero />}>
      <div className="px-4 pt-8 pb-20 lg:px-8 lg:pt-[34.5px]">
        <SectionHeading mono>README</SectionHeading>
        <p className="mt-5 text-[15px]/[24.4px] text-foreground/80">
          API testing that lives{" "}
          <strong className="font-medium text-foreground">
            inside your agent
          </strong>
          . It reads your OpenAPI document, writes the tests, runs them and
          explains what broke, with{" "}
          <strong className="font-medium text-foreground">
            53 tools in one local server
          </strong>
          .
        </p>
        <div className="mt-8">
          <InstallBox />
        </div>
        <div className="mt-6">
          <ClientMarquee />
        </div>
        <div className="mt-2.25">
          <SectionHeading>Features</SectionHeading>
          <div className="mt-4">
            <Features />
          </div>
        </div>
        <Section title="How it works">
          <HowItWorks />
        </Section>
        <Section title="A session">
          <Session />
        </Section>
        <Section title="Failures, explained">
          <FailureExample />
        </Section>
        <Section title="Integrations">
          <Integrations />
        </Section>
      </div>
      <Footer />
    </SplitLayout>
  );
}
