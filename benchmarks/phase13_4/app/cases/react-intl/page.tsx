import { IntlProvider, FormattedMessage } from "react-intl";
export default function P() { return <IntlProvider locale="en"><FormattedMessage id="hi" defaultMessage="Hi" /></IntlProvider>; }
